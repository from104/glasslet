# Glasslet Memo 설계안 및 구현물 검증 보고서 (Antigravity 검증)

- **검증 대상**:
  - 설계안: [MEMO-DESIGN.md](MEMO-DESIGN.md) (참고: [STICKY-NOTES-ANALYSIS.md](STICKY-NOTES-ANALYSIS.md), [SUITE-PLAN.md](SUITE-PLAN.md), [CLAUDE.md](../CLAUDE.md), [ROADMAP.md](../ROADMAP.md))
  - 구현물: `crates/glasslet-memo-core`, `crates/glasslet-memo`, `crates/glasslet-shell`, `crates/glasslet-cli`, `packaging/`
- **검증자**: Antigravity (코드 정적 감사 + 테스트/릴리스 벤치마크 실행 + 웹 교차 검증)
- **검증일**: 2026-11-29

전반적으로 `glasslet-memo-core`의 기본 구조(폴더=보드, 순수 `.md` 바이트 보존, 1,000장 검색 릴리스 16ms 이내)와 테스트 36건·clippy 무경고 통과는 깔끔하다. 그러나 **실제 사용 시 데이터 손실로 직결되는 치명적 구현 버그 6건, 핵심 UI/링크/보기모드 오동작 7건, OS/보안/성능 결함 7건, 설계안 자체의 모순 및 1차(v0.1) 미구현 항목**이 다수 확인되어 현 상태로 배포하기 어렵다.

---

## 1. 치명적 구현 버그 (데이터 손실 · 패닉 · 보안)

### 1-1. 편집 중인 메모가 외부에서 이름 변경/삭제되면 **물어보지도 않고 창을 닫아 입력 내용 영구 유실**
- **위치**: [main.rs](../crates/glasslet-memo/src/main.rs#L1897-L1917) (`apply_scan`)
- **원인**:
  1. `apply_scan`은 2초마다 디스크를 스캔해 사라진 파일(`removed`)과 새로 생긴 파일(`added`)을 **본문 텍스트 완전 일치(`m.text == text`)**로 짝맞춘다.
  2. 사용자가 메모 창에서 텍스트를 수정 중(`dirty == true`, 아직 500ms 저장 전이거나 `held == true`)일 때, 외부 편집기나 동기화 클라이언트가 그 파일 이름을 바꾸거나 이동하면 창 안의 `ui.get_source()`와 디스크의 새 파일 텍스트가 달라 **`twin` 매칭이 실패**한다.
  3. 실패 시 `else` 분기가 **`a.wins.remove(i); w.ui.hide(); a.prefs.memos.remove(&r);`를 무경고 실행**해 사용자가 작성 중이던 텍스트가 통째로 증발한다.
  4. **부가 결함 2건**:
     - 열려 있지 않은(숨김·보드) 메모가 밖에서 이름 바뀌면 `added`와 매칭조차 하지 않고 `prefs.memos.remove(&r)`로 설정을 삭제한다([main.rs](../crates/glasslet-memo/src/main.rs#L1900-L1903)).
     - 열린 메모가 외부 rename으로 매칭되더라도 `prefs`만 갱신하고 **`board.json`의 카드(`cards[r]` → `cards[to]`)를 옮기지 않아**, 다음 보드 동기화 시 **틴트·보드 위치·크기가 모두 초기화**된다.

### 1-2. 저장 실패 시 `dirty` 플래그를 미리 꺼버려 수정 내용 유실 + 보이지 않는 오류 토스트
- **위치**: [main.rs](../crates/glasslet-memo/src/main.rs#L516-L521), [main.rs](../crates/glasslet-memo/src/main.rs#L172-L175)
- **원인**:
  - `save_win_as`가 `a.store.write(&path, &text)`를 호출하기 **전에** `a.wins[i].dirty = false;`로 초기화한다. 일시적 I/O 오류(Windows 동기화 잠금, 디스크 용량 부족 등)로 쓰기가 실패해도 `dirty`가 `false`가 되어 **자동 재시도가 일어나지 않으며**, 창을 닫거나 앱을 종료하면 수정 내용이 조용히 사라진다.
  - `App::show_toasts()`는 오직 `self.list.set_toasts(...)`만 갱신한다. **목록 창이 닫혀 있으면 저장 실패·삭제 실패 오류 토스트를 사용자가 전혀 볼 수 없다.**

### 1-3. Path Traversal(`..`) 검증 부재 및 UTF-8 슬라이싱 패닉 위험
- **위치**: [store.rs](../crates/glasslet-memo-core/src/store.rs#L109-L115), [store.rs](../crates/glasslet-memo-core/src/store.rs#L274), [store.rs](../crates/glasslet-memo-core/src/store.rs#L316), [store.rs](../crates/glasslet-memo-core/src/store.rs#L341), [store.rs](../crates/glasslet-memo-core/src/store.rs#L384-L406)
- **원인**:
  1. `Store::abs()`, `restore()`, `purge()`가 `rel.split('/')`로 경로를 그대로 `push`하며 `..`이나 절대 경로, `\`(Windows 구분자)를 거부하지 않는다. 향후 `glasslet-cli memo`나 IPC에서 경로 인자가 들어올 경우 **데이터 폴더 바깥의 임의 파일 읽기/쓰기/영구 삭제(`purge`)가 가능**하다.
  2. `rename_for_title`/`move_to`/`trash`/`restore`에서 `.md` 확장자 제거를 `strip_suffix` 대신 `&name[..name.len() - 3]` / `saturating_sub(3)`으로 하드코딩했다. `.md`로 끝나지 않고 멀티바이트 UTF-8 문자가 포함된 문자열(예: `"가a"`, 4바이트 → index `1`)이 들어오면 **UTF-8 문자 경계 위반으로 즉시 `panic`** 한다.

### 1-4. 동시 쓰기 안전성 결함 (`glasslet-shell::paths::write_atomic` 미재사용) + Windows 예약어 누락
- **위치**: [lib.rs](../crates/glasslet-memo-core/src/lib.rs#L31-L52), [names.rs](../crates/glasslet-memo-core/src/names.rs#L48-L50), [store.rs](../crates/glasslet-memo-core/src/store.rs#L293)
- **원인**:
  1. `glasslet-shell`에 PID+시퀀스 기반 고유 임시파일을 쓰는 `paths::write_atomic`과 `DirLock`이 이미 존재하는데도([paths.rs](../crates/glasslet-shell/src/paths.rs#L48-L81)), `glasslet-memo-core`가 독자적으로 고정 이름 `.{name}.glasslet-tmp`를 쓰는 `write_atomic`을 중복 구현했다. GUI와 `glasslet-cli memo`가 동시에 같은 파일이나 `board.json`을 저장하면 **임시 파일이 서로 충돌·손상**된다(`CLAUDE.md` 공용 코드 원칙 위반).
  2. `move_file`/`trash`/`restore`의 `std::fs::rename`에는 Windows 재시도 로직이 전혀 없다.
  3. `names::stem_from_title`의 Windows 예약어 검사가 전체 문자열(`upper.as_str()`)만 검사한다. Windows는 **`CON.txt.md`, `NUL.backup.md`, `COM1.2.md`처럼 점(`.`) 앞의 첫 부분이 예약어인 파일명도 금지**하므로 `stem.split('.').next()`를 검사해야 한다.

### 1-5. 제목 입력 중 500ms마다 파일 Rename 폭풍 발생
- **위치**: [main.rs](../crates/glasslet-memo/src/main.rs#L522-L529)
- **원인**: 500ms 자동 저장 때마다 즉시 `rename_for_title`을 호출한다. 사용자가 첫 줄 제목을 타이핑하면서 잠깐씩 멈출 때마다 `회.md` → `회의.md` → `회의록.md`로 **파일 rename이 연쇄 발생**해 Syncthing·Dropbox·OneDrive·git에서 대량의 동기화 이벤트와 충돌 사본을 유발한다. (본문 저장은 500ms로 유지하되, **파일명 동기화는 포커스 이탈/창 숨김 시** 또는 훨씬 긴 유휴 시간 뒤에 수행하는 것이 안전하다.)

### 1-6. `board.json` 외부 변경 영구 무시 + `delete_memo`의 충돌 무시
- **위치**: [store.rs](../crates/glasslet-memo-core/src/store.rs#L430-L432), [main.rs](../crates/glasslet-memo/src/main.rs#L632-L638)
- **원인**:
  - `Store::reload_board`가 정의만 되어 있고 **코드베이스 어디에서도 호출되지 않는 dead code**다. 다른 PC 동기화나 CLI가 `board.json`을 바꿔도 메모리 캐시가 갱신되지 않으며, 다음 조작 때 외부 변경을 덮어쓴다.
  - `delete_memo`는 `save_win(app, i)` 호출 후 `held == true`(외부 변경 충돌 감지) 여부를 확인하지 않고 즉시 파일을 휴지통으로 옮긴다.

---

## 2. UI · UX · 마크다운 · Slint 구현 버그

### 2-1. 기본(`auto`) 모드에서 **렌더된 메모의 링크 클릭이 100% 먹통**
- **위치**: [parts.slint](../crates/glasslet-memo/ui/parts.slint#L103-L113), [memo.slint](../crates/glasslet-memo/ui/memo.slint#L240)
- **원인**: `MdView`에서 `StyledText` 바로 뒤에(위에) `if root.edit-on-click: TouchArea { clicked => { root.edit(); } }`를 덮어놓았다. 기본 설정(`view-mode == "auto"`)에서는 `edit-on-click`이 `true`이므로, Slint hit-testing 규칙상 상단 `TouchArea`가 **모든 클릭을 가로채 `StyledText.link-clicked`가 영원히 호출되지 않는다.** 주석은 "소스에서 열면 된다"고 적었으나 소스 편집기(`TextInput`)에는 링크 열기 기능이 없다.

### 2-2. 설정에서 보기 모드를 `"렌더(Rendered)"`로 바꿔도 열린 창이 **소스 모드로 고정되는 논리 버그**
- **위치**: [main.rs](../crates/glasslet-memo/src/main.rs#L1184-L1188), [memo.slint](../crates/glasslet-memo/ui/memo.slint#L70)
- **원인**:
  - `memo.slint:70`: `property <bool> show-source: root.read-only ? false : view-mode == "auto" ? editor.has-focus : !root.rendered;`
  - 설정에서 `view`를 `"auto"` → `"render"`로 바꿔도 `main.rs:1187`은 `w.ui.set_view_mode("render")`만 호출하고 `w.ui.set_rendered(true)`를 설정하지 않는다. 기존 창의 `rendered`가 `false`이므로 `!root.rendered == true`가 되어 **오히려 소스 모드로 고정**된다.
  - 또한 `Ctrl+E`나 `…` 메뉴로 보기를 전환할 때 **`board.json`의 `card.view`를 저장하는 코드가 전혀 없어**, 설계서 §6의 "카드별 마지막 보기 상태 기억"이 작동하지 않는다.

### 2-3. 마크다운 인라인/태그/취소선/HTML 파싱 결함 4건
- **위치**: [md.rs](../crates/glasslet-memo-core/src/md.rs#L102-L106), [md.rs](../crates/glasslet-memo-core/src/md.rs#L184-L222), [view.rs](../crates/glasslet-memo/src/view.rs#L30-L36), [view.rs](../crates/glasslet-memo/src/view.rs#L94-L98)
- **발견된 결함**:
  1. **URL 앵커 파괴**: `inline_with_tags`가 `prev`가 비영숫자(`/` 등)이고 다음 문자가 영숫자인 모든 `#`에 `<font color="...">`를 삽입한다. 따라서 `[문서](https://example.com/#section)`가 `[문서](https://example.com/<font color="...">#section</font>)`로 변조되어 **링크가 깨진다.**
  2. **태그 기준 불일치**: `md::tags()`는 `#2026` 같은 순수 숫자를 태그에서 제외하지만(`L215`), `inline_with_tags()`는 숫자를 제외하지 않아 `#2026`에 태그 색을 입힌다. 설계서 §6의 `#태그` 클릭 검색도 미구현.
  3. **HTML 미이스케이프 & 취소선 중첩 깨짐**: 설계서 §6은 "표·HTML은 원문 그대로"라 했으나, `view.rs:30-35`가 본문의 `<` `>`를 이스케이프하지 않고 `StyledText::from_markdown`에 넘긴다(본문에 `<font>`나 닫히지 않은 `<`가 있으면 HTML로 해석되거나 그 줄 전체의 마크다운 서식이 깨져 평문 폴백). 또한 이미 취소선이 있는 체크박스(`- [x] ~~old~~ new`)에 `~~...~~`를 덧씌워 `~~~~old~~ new~~`가 된다.
  4. **코드 펜스 & `excerpt` 오탐**: ```` ``` ````로 연 코드 블록이 내부의 `~~~`로 닫혀버린다(`md.rs:102`). `view::excerpt`는 `text.find(title.as_str())`로 제목 위치를 찾아서, `- [x] x` 같은 줄에서는 제목 `"x"`가 체크박스 안 `[x]`의 `x`에 매칭되어 검색 하이라이트 위치가 어긋난다.

### 2-4. 보드 화면(`board.slint`)의 성능·레이아웃·조작 버그 4건
- **위치**: [board.slint](../crates/glasslet-memo/ui/board.slint#L115-L133), [board.slint](../crates/glasslet-memo/ui/board.slint#L270), [board.slint](../crates/glasslet-memo/ui/board.slint#L355-L364), [main.rs](../crates/glasslet-memo/src/main.rs#L1722-L1728)
- **발견된 결함**:
  1. **스크롤 시 초당 60~120회 디스크 쓰기**: `scroll-event`가 매 휠/트랙패드 틱마다 `root.view-changed` → `save_board` → `write_atomic`을 동기 실행한다(디바운스 전무).
  2. **최소 창 폭에서 검색창 음수 폭**: `BoardWindow`의 `min-width`는 `360px`인데 검색창 폭이 `min(root.width - 420px, 280px)`로 계산되어 좁히면 **폭이 `-60px`로 음수**가 된다.
  3. **카드 리사이즈 데드존**: 최소 크기(`80×60`) 이하로 드래그 시 `root.dw`/`dh`가 음수로 계속 누적되어, 다시 키울 때 한참 반응하지 않는다.
  4. **"다른 보드 N장" 클릭 불가 & 미완성 메뉴 코드**: 설계서 §5는 "다른 보드 3장" 칩 클릭 이동을 명시했으나 단순 `Text`로만 표시된다. [main.rs](../crates/glasslet-memo/src/main.rs#L1722-L1727)의 `card_menu`에는 `TINTS`를 돌며 `let _ = name;` 후 구분선 하나만 넣고 끝나는 미완성 루프가 남아 있다.

### 2-5. 단축키 결함 및 `CLAUDE.md` 핵심 접근성(한 키 입력) 원칙 위반
- **위치**: [memo.slint](../crates/glasslet-memo/ui/memo.slint#L113-L119), [memo.slint](../crates/glasslet-memo/ui/memo.slint#L210-L219), [list.slint](../crates/glasslet-memo/ui/list.slint#L160-L180), [main.rs](../crates/glasslet-memo/src/main.rs#L920), [CLAUDE.md](../CLAUDE.md#L13)
- **원인**:
  1. **CapsLock / 한글 IME에서 모든 Ctrl 단축키 실패**: `e.text == "e"`, `"n"`, `"w"`, `"d"`, `"f"`처럼 소문자 ASCII만 비교해 CapsLock이나 한글 입력 상태에서는 단축키가 동작하지 않는다(Slint 1.16+의 `KeyBinding` / `@keys(...)` 미사용).
  2. **약속된 단축키 누락**: 목록 메뉴에 `"F1"`을 표시했지만 `list.slint`에 `Key.F1` 핸들러가 없고, 메모 창에 `Ctrl+Z`(삭제 되돌리기)와 취소선 단축키(`memo_command`에 `"strike"`는 구현되어 있으나 호출 경로 없음)가 빠져 있다.
  3. **접근성 원칙 정면 위반**: `CLAUDE.md`는 `"Keys are one character where possible … avoid modifier combos."`를 최상위 규칙으로 명시했으나, Memo는 `Ctrl+N/E/B/I/K/W/D/F/Z`는 물론 **3키 동시 입력(`Ctrl+Shift+C`)**까지 요구하며 단일키·래치 대체 수단이 전혀 없다.

### 2-6. 검색 엔진: 한국어 퍼지 검색 사실상 미동작 + 캐시 메모리 누수
- **위치**: [search.rs](../crates/glasslet-memo-core/src/search.rs#L100-L106), [search.rs](../crates/glasslet-memo-core/src/search.rs#L140-L165), [main.rs](../crates/glasslet-memo/src/main.rs#L68)
- **원인**:
  - `typos_allowed`가 3글자 이하를 `0`으로 막고 음절(`char`) 단위로 편집 거리를 잰다. 영어는 4자(`meetng`)면 오타가 허용되지만, **한국어는 대부분 핵심 명사가 2~3음절(`기현`, `보고서`, `회의록`, `장보기`)이라 오타 1글자(`보거서`, `기헌`)도 전혀 매칭되지 않는다.** (한국어 퍼지 검색이 실질적으로 작동하려면 자모 분해 기반 거리 계산이나 2~3음절 기준 별도 적용이 필요하다.)
  - `App::prepared` 캐시에서 삭제되거나 이름 바뀐 메모 키를 한 번도 정리하지 않아 장기 실행 시 메모리가 계속 누적된다.
  - `list.slint`의 `PopupMenu`에 스크롤(`Flickable`)이 없어 보드가 10~15개 이상 늘어나면 `"Move to …"` 항목이 창 아래로 잘려 클릭할 수 없다.

### 2-7. 접힌 최소 창(200×110)에서 제목 미표시 & 미사용 의존성·복사된 아이콘
- **위치**: [memo.slint](../crates/glasslet-memo/ui/memo.slint#L146-L151), [memo.slint](../crates/glasslet-memo/ui/memo.slint#L176), [Cargo.toml](../crates/glasslet-memo/Cargo.toml#L10), `crates/glasslet-memo/ui/icon.png`
- **원인**:
  - 창 높이가 120px 이하로 줄어들면 `body`가 숨겨져 위 띠만 남는데, 위 띠에 메모 제목이 표시되지 않아 어떤 메모인지 구분할 수 없다.
  - `glasslet-memo/Cargo.toml`에 `arboard`가 선언되어 있으나 **코드 어디에서도 사용하지 않는다**(`CLAUDE.md`의 "Size matters" 위반).
  - `crates/glasslet-memo/ui/icon.png`는 `glasslet-calc/ui/icon.png`와 **바이트 단위 완전 동일**한 계산기 아이콘이다.

---

## 3. OS · 플랫폼 · 아키텍처 결함 (웹 검증 포함)

### 3-1. 단일 인스턴스(`instance.lock`) 설계 결함: 2초마다 SSD 쓰기 + 크래시 후 6초 실행 차단
- **위치**: [main.rs](../crates/glasslet-memo/src/main.rs#L1926-L1967), [main.rs](../crates/glasslet-memo/src/main.rs#L2052-L2059), [main.rs](../crates/glasslet-memo/src/main.rs#L2193-L2208)
- **원인**:
  1. 2초마다 `instance.lock` 파일을 덮어쓰며(하루 43,200회 디스크 쓰기 + 유휴 CPU 깨움), `FRESH = 6s` 기준이라 **크래시 후 최대 6초 동안 앱을 다시 열 수 없다**(새 프로세스가 `raise` 파일만 남기고 즉시 종료).
  2. 동시 실행 시 TOCTOU 레이스 컨디션, 시스템 절전 복귀 직후 6초 경과로 인한 **중복 인스턴스 실행**이 발생한다.
  3. 주석([main.rs](../crates/glasslet-memo/src/main.rs#L78))에는 `scratch` 모드에서 단일 인스턴스 잠금을 끈다고 적었으나, `main()`의 잠금 검사·`touch`에 `!scratch` 조건이 빠져 있다.
- **권장 해법**: [CLOCK-DESIGN-REVIEW.md](CLOCK-DESIGN-REVIEW.md)와 동일하게 **`interprocess` 크레이트의 `local_socket`**(Linux Unix Domain Socket / Windows Named Pipe)로 통합하면 단일 인스턴스·크래시 즉시 해제·2차 실행 시 목록 창 올리기·향후 CLI IPC를 디스크 쓰기 없이 한 번에 해결할 수 있다.

### 3-2. `autostart` 구현의 플랫폼별 실패 3건 (Flatpak · Snap · AppImage · Windows)
- **위치**: [main.rs](../crates/glasslet-memo/src/main.rs#L1969-L2027)
- **웹 검증 + 코드 확인 결과**:
  1. **Flatpak / Snap 완전 실패**: `FLATPAK_ID` / `SNAP`을 감지해 `Exec=` 문자열만 바꾸고 실제 파일은 `$XDG_CONFIG_HOME/autostart/`에 직접 쓴다. 샌드박스 내부의 `$XDG_CONFIG_HOME`은 호스트 `~/.config`가 아니라 격리 경로(`~/.var/app/<id>/config` 등)이므로 **자동 시작이 전혀 등록되지 않는다.** 반드시 **`org.freedesktop.portal.Background`** D-Bus 포털(`zbus`는 이미 `Cargo.lock`에 포함)을 호출해야 한다.
  2. **AppImage 경로 깨짐**: `std::env::current_exe()`는 일회성 마운트 경로(`/tmp/.mount_…/usr/bin/glasslet-memo`)를 반환하므로 재부팅 후 실행이 불가능하다. `$APPIMAGE` 환경 변수를 우선 사용해야 한다.
  3. **Windows 콘솔 창 깜빡임**: `#![windows_subsystem = "windows"]` 앱에서 `Command::new("reg")`를 실행할 때 `CREATE_NO_WINDOW`(`0x08000000`) 플래그를 주지 않아, 첫 실행·설정 변경 때마다 **검은 CMD 창이 깜빡인다.** (또는 `RegSetValueExW` Win32 API 직접 호출 권장.)
  4. **부팅 시 빈 상태 동작**: 떠 있던 메모가 0개일 때 자동 시작으로 부팅하면 `if floating.is_empty()`에 걸려 목록 창이 매 부팅마다 화면에 뜬다(`--autostart` 구분 없음).

### 3-3. 파일 감시(`notify`) 미구현 → 2초 메인 스레드 동기 풀스캔
- **위치**: [main.rs](../crates/glasslet-memo/src/main.rs#L2193-L2198), [store.rs](../crates/glasslet-memo-core/src/store.rs#L162-L197)
- **원인**:
  - 설계서 §4·§8·§9의 `notify` 크레이트 대신 2초마다 **UI 스레드에서 동기적으로 전체 디렉터리 트리 `read_dir` + `stat`**을 돌린다. 1,000장 규모나 동기화 폴더/Windows Defender 환경에서는 주기적 UI 끊김과 배터리 소모를 유발한다.
  - 변경 감지가 `(mtime_ms, len)`만 비교하므로, 같은 밀리초(또는 저해상도 FS)에서 같은 길이의 편집(예: `- [ ]` → `- [x]`)이 일어나면 외부 변경을 놓친다.

### 3-4. 멀티모니터 · 혼합 DPI 위치 복원 및 Windows `live_resize` 미적용
- **위치**: [window.rs](../crates/glasslet-shell/src/window.rs#L101-L191), [prefs.rs](../crates/glasslet-memo-core/src/prefs.rs#L35-L43)
- **웹 검증 + 코드 확인 결과**:
  1. **설계서 §2 위반**: 설계서는 Windows에 대해 `"논리 좌표 + 모니터 식별 저장"`과 `"화면 밖이면 안으로 보정"`을 명시했으나, 구현은 `PhysicalPosition`만 저장하고 모니터 ID가 없으며, `restore_position`은 화면 밖 좌표를 **보정(clamp)하지 않고 통째로 무시**한다. Windows Per-Monitor V2 혼합 DPI(100%+200%) 환경에서 `PhysicalPosition` 복원은 모니터 경계에서 위치가 어긋나는 `winit` 알려진 문제가 있다.
  2. **순수 Wayland 폴백 누락**: 설계서 §2의 "XWayland가 없을 때 토스트 안내 후 보드 화면으로 전환"이 구현되어 있지 않다.
  3. **Windows 리사이즈 멈춤**: `glasslet-shell::window::live_resize`가 단일 창 `thread_local` 전용이라 다중 창인 Memo에 적용되지 않았다(다중 `HWND` 맵으로 확장 필요).

---

## 4. 설계안(`MEMO-DESIGN.md`) 자체의 모순 및 보완 필요 사항

### 4-1. `SUITE-PLAN.md` 및 `CLOCK-DESIGN.md`와의 ID 계약 충돌
- [SUITE-PLAN.md](SUITE-PLAN.md)는 Windows 호환을 위해 **파일명 = 고정 ID(ULID)**를 권장했으나, [MEMO-DESIGN.md](MEMO-DESIGN.md) §4는 **파일명 = 제목 + 제목 변경 시 파일명 변경**으로 뒤집었다.
- 이 선택은 외부 편집기 가독성 면에서 매력적이지만, 다음 부작용을 설계안에 전혀 대비하지 않았다:
  1. **Clock/CLI/링크 참조 깨짐**: [CLOCK-DESIGN.md](CLOCK-DESIGN.md) §5의 `open` 명령이나 `glasslet-cli memo edit <ID>`가 파일 경로를 ID로 쓰면, 제목 한 글자만 고쳐도 모든 외부 참조가 끊어진다.
  2. **다중 PC 동기화 시 창 위치 초기화**: PC A에서 제목을 바꾸면 PC B의 로컬 `settings.json`은 옛 경로를 가리키므로 창 위치·항상 위 상태가 초기화된다.
  3. **중첩 8단계 × 60자 = 최대 480자**: `names.rs`의 `MAX_STEM = 60` + `MAX_DEPTH = 8` 조합은 Windows 기본 `MAX_PATH(260자)`를 초과할 수 있다.

### 4-2. §6 편집기 설계("문법 강조 + 1/2 여백 줄 선택")의 Slint 1.19 실현성 갭
- 설계서 §6은 `"Slint 제약 확인 필요 → 1차 착수 전 시험 구현으로 확인"`이라 적었으나, 검증 없이 구현에 착수해 **핵심 편집 기능 3종(문법 강조, 왼쪽 1/2 여백 줄 선택, 렌더 블록 선택→원문 복사)**이 모두 빠졌다.
- **기술적 현실**: Slint 1.19 `TextInput`은 단일 스타일만 지원하며, 자체 편집 위젯을 구현하려면 **한글 IME(조합/후보창 위치)·워드랩·선택·Undo/Redo·AccessKit 접근성**까지 모두 재구현해야 해 공수가 매우 크다.
- **권장 조정**: 자체 위젯을 억지로 만들기보다 ① 현재 `TextInput` 위에서 바로 구현 가능한 **`Alt+↑/↓` 줄 이동, `Tab`/`Shift+Tab` 들여쓰기, `Ctrl+T` 취소선**을 1차에 넣고, ② 문법 강조·여백 선택은 Slint 리치 텍스트 편집기 API 지원 여부 또는 전용 설계 결정 후 별도 마일스톤으로 분리하는 것이 현실적이다.

### 4-3. §7 잠금(2차) 암호화 설계의 보안 허점 4건
- **설계 내용**: `"Argon2id(암호) → 마스터 키, 메모 본문은 XChaCha20-Poly1305. 마스터 키는 처음 잠글 때 만든 복구 키로도 풀 수 있게 이중 포장."`, `"회의 메모.md.glock (제목만 파일 이름에 노출, 설정으로 제목도 숨김)"`.
- **보안 검증 결과**:
  1. **KEK/DEK 계층 명확화 필요**: 무작위 256-bit **DEK(마스터 키)**를 별도 생성하고, 이를 ① `Argon2id(암호, salt)`로 유도한 KEK와 ② 고엔트로피 복구 키(KEK2)로 각각 XChaCha20-Poly1305 래핑해 `.glasslet/vault.json`에 저장하는 구조로 명시해야 한다(암호 변경 시 전체 파일 재암호화 불필요).
  2. **파일명 제목 노출 vs 숨김 모순**: "설정으로 제목도 숨김"일 때 파일명 규칙(랜덤 UUID + 암호화된 메타데이터 매핑 등)이 미정의다. 또한 평문 제목 노출 자체가 민감 정보 유출 경로다.
  3. **Nonce · AAD · 메모리 소거 누락**: 파일마다 독립 192-bit 랜덤 Nonce + 버전 헤더 + **AAD(파일 식별자 바인딩으로 파일 바꿔치기 방지)**가 필수이며, Rust 메모리 내 키·평문은 반드시 **`zeroize`(`ZeroizeOnDrop`)**로 소거하고 잠금 시 Slint `source`/`lines` 및 `prepared` 검색 인덱스에서 즉시 제거해야 한다.
  4. **화면 잠금 감지**: Linux에서 `logind` `LockedHint` 외에 `org.freedesktop.ScreenSaver.GetActive` 병행 확인 필요([CLOCK-DESIGN-REVIEW.md](CLOCK-DESIGN-REVIEW.md)와 동일).

### 4-4. §3 밝은 테마(라이트 모드) 요구와 `glasslet-ui` 아키텍처 충돌
- [MEMO-DESIGN.md](MEMO-DESIGN.md) §3은 설정에 `"테마(밝게/어둡게/시스템)"`을 포함했으나, `glasslet-ui` 전체가 `#ffffff` 흰 글씨 기준의 어두운 유리로 하드코딩되어 있고 [ROADMAP-en.md](../ROADMAP-en.md#L34)도 `"Glasslet is always glass on dark"`라 명시한다. 라이트 모드를 유지할지, 스위트 전체 정책에 맞춰 뺄지 결정이 필요하다.

---

## 5. 설계안(1차 v0.1) vs 실제 구현 달성도 대조표

| 1차(`memo-v0.1`) 항목 | 상태 | 상세 갭 |
|---|---|---|
| 데스크톱 스티커 창 (위치·크기·틴트·항상 위) | **부분 완료** | XWayland/Win 실기기 미검증, 모니터 ID·화면밖 클램핑·순수 Wayland 폴백 누락 |
| 목록 창 (검색·그룹·설정·휴지통·도움말) | **부분 완료** | 우클릭 메뉴에 **틴트 변경 누락**, `F1` 미동작, 데이터 폴더 변경 UI 없음, 라이트 테마 없음 |
| 보드 화면 (카드 배치·줌/팬·검색 하이라이트) | **부분 완료** | **바탕화면으로 카드 끌기 미구현**, 휠 스크롤 디스크 쓰기 폭주, 최소폭 음수 검색칸, "다른 보드 N장" 클릭 불가 |
| 자동 저장 & 외부 변경 대응 | **결함 있음** | `dirty` 선초기화 유실 버그, 500ms rename 폭풍, `dirty` 파일 외부 rename 시 창 강제 종료 유실, `board.json` 미갱신 |
| md 토글 & 편집기 | **결함 있음** | `auto` 모드 **링크 클릭 불가**, `"render"` 설정 전환 버그, `card.view` 미저장, `/#anchor` 파괴, 문법강조·여백선택·`Alt+↑/↓`·`Tab`·`#태그` 클릭 미구현 |
| 즉시 검색 (초성·퍼지·1000장 < 16ms) | **부분 완료** | 릴리스 1,000장 검색 < 16ms 달성 확인, 단 한국어 2~3음절 퍼지 미동작·캐시 누수 |
| 파일 감시 (`notify`) | **미구현** | 2초 UI 스레드 동기 풀스캔으로 대체됨 |
| 트레이 아이콘 & 단일 인스턴스 | **미구현/결함** | 트레이 미구현(Slint 1.19 내장 `SystemTrayIcon` 활용 가능); `instance.lock` 2초 SSD 쓰기 + 크래시 6초 락 |
| **`glasslet-cli memo …`** | **완전 미구현** | `glasslet-cli`가 이미 `devel`에 머지됐는데도 [main.rs](../crates/glasslet-cli/src/main.rs#L69)에서 미구현 에러 반환 |
| 자동 시작 설정 | **결함 있음** | Flatpak/Snap 불가, AppImage 깨짐, Windows `reg.exe` 콘솔 깜빡임 |
| 패키징 · CI · 전용 아이콘 | **미구현** | `ci.yml` 테스트만 자동 포함; `build.sh`/`release.yml`/Flatpak/Snap/MSI/NSIS 및 전용 아이콘 전무 |

---

## 6. 잘 설계·구현된 부분 & 우선순위별 수정 권고

### 유지·계승할 장점
- **순수 `.md` 폴더 원칙**: 앞머리(frontmatter) 없이 바이트를 100% 보존하고 `.glasslet/`에 메타데이터를 격리한 구조와 `bytes_are_kept_exactly`, `lossy_files_are_never_written` 테스트는 매우 탄탄하다.
- **검색 속도**: `Prepared` 사전 인덱싱 덕분에 릴리스 빌드에서 1,000장 검색 4개 쿼리가 합계 0.10s(쿼리당 16ms 이내)로 목표를 실제 충족했다.
- **번역 완전성 자동 테스트**: `strings.tsv` 하나로 Rust/Slint(`build.rs` `.po` 생성)를 통합하고 `every_word_is_translated` 테스트로 누락을 자동 차단한 설계는 훌륭하다.
- **알 수 없는 JSON 키 보존**: `board.json`과 `settings.json` 모두 `other: Map<String, Value>`로 향후 버전 필드를 보존한다.

### 수정 우선순위 권고
1. **P0 (즉시 수정 — 데이터 손실/치명적 버그)**
   - `apply_scan`에서 `dirty` 창 강제 닫기 제거(외부 충돌 배너 표시) + 비열린/열린 파일 외부 rename 시 `board.json` 카드 동시 이전
   - `save_win_as`에서 `write` 성공 후에만 `dirty = false`, 메모/보드 창에도 오류 알림 표시, `rename_for_title`을 포커스 이탈/창 숨김 시점으로 이동
   - `Store::abs`/`restore`/`purge` 경로 탈출(`..`) 차단 + UTF-8 안전 `strip_suffix` + `names.rs` 점 앞 Windows 예약어 검사 + `glasslet-shell::paths::write_atomic` 통합
   - `parts.slint` `auto` 모드 링크 클릭 차단 해결 + `main.rs` `"render"` 설정 전환 버그 및 `card.view` 저장 수정 + `inline_with_tags` URL `/#anchor` 파괴 및 HTML 이스케이프 수정
2. **P1 (v0.1 완성도 — 성능·OS·UX)**
   - `board.slint` 스크롤 `save_board` 디바운스(300~500ms) + 검색창 최소폭 클램핑 + 리사이즈 데드존 수정
   - `instance.lock` 2초 폴링 → `interprocess` 로컬 소켓 IPC 전환 + `notify` 디렉터리 감시 전환 + Slint 1.19 `SystemTrayIcon` 연동
   - `autostart`: Windows `CREATE_NO_WINDOW`(또는 Win32 API), Flatpak/Snap `org.freedesktop.portal.Background`, AppImage `$APPIMAGE` 대응
   - 단축키: Slint `KeyBinding` 전환(CapsLock/IME 대응), `F1`/`Ctrl+Z` 추가, `CLAUDE.md` 한 키 접근성용 단일키/팔레트 경로 추가, 미사용 `arboard` 제거
3. **P2 (범위 마감 및 설계안 동기화)**
   - `glasslet-cli memo` 구현 및 패키징(`glasslet-suite` 통합) + Memo 전용 아이콘 제작
   - `MEMO-DESIGN.md` 개정: §6 편집기 현실화, §7 KEK/DEK + `zeroize` + AAD 명세 보강, §11 열린 결정 확정, `SUITE-PLAN.md`와의 ID/라이트테마 충돌 해소
