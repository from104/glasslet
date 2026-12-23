# Glasslet Suite 계획 (계획 단계, 코드 변경 없음)

제품군 이름: **Glasslet Suite** (글래슬릿 스위트). 하위 앱은 직관형 "Glasslet + 보통 단어" (기현님 2026-11-29).
- 로고·아이콘에서 Glass와 let을 시각적으로 나눠 철자 기억을 돕는다 (예: "Glass" 굵게 + "let" 가늘게).
- 이름 충돌 주의: 영국 "Glasslet Software"(glasslet.co.uk)가 Windows 소형 앱을 Microsoft Store에 배포 중. 스토어 등록 시 설명에 "Glasslet Suite"와 GitHub 출처를 분명히 적는다.

결정 (기현님, 2026-11-28): B안. 한 워크스페이스, 공용 crate + 앱마다 따로 실행파일.

## 이름

| 역할 | crate / 실행파일 | 표시 이름 | 앱 ID | 설정 폴더 |
|---|---|---|---|---|
| 계산기 | `glasslet-calc` | Glasslet Calc | `io.github.from104.glasslet.calc` | `~/.config/glasslet/calc/` |
| 메모(포스트잇) | `glasslet-memo` | Glasslet Memo | `io.github.from104.glasslet.memo` | `~/.config/glasslet/memo/` |
| 일정 | `glasslet-day` | Glasslet Day | `io.github.from104.glasslet.day` | `~/.config/glasslet/day/` |
| 할일 | `glasslet-todo` | Glasslet Todo | `io.github.from104.glasslet.todo` | `~/.config/glasslet/todo/` |
| 시계·알람 | `glasslet-clock` | Glasslet Clock | `io.github.from104.glasslet.clock` | `~/.config/glasslet/clock/` |
| 파일관리자 | (나중에) `glasslet-files` | | | |

공용 crate:
- `glasslet-ui`: Slint 부품, 창 껍데기(GlassWindow: 타이틀바, ≡ 메뉴, 고정/최소화/닫기, 틴트·불투명도 바, 빈 곳 드래그), 틴트, 토스트·메뉴·확인 대화상자·툴팁, 설정·문서 페이지
- `glasslet-shell`: 디스플레이 서버 선택, XWayland 배율, KDE 블러, 설정 폴더·원자적 저장, i18n, 로컬 시간, 클립보드, 공통 설정(언어, 틴트 기본값)
- `glasslet-core` → `glasslet-calc-core` (계산 엔진 전용임을 이름에 드러냄)

공통 설정: `~/.config/glasslet/shared.json` (언어, 기본 틴트, 모션). 앱별 설정이 덮어씀.

환경 변수: `GLASSLET_CONFIG_DIR`는 폴더 루트(그 아래 calc/ 등), 디버그 변수는 그대로.

## 기존 사용자 이전 (정보 유실 방지)
- 계산기가 처음 뜰 때 `~/.config/glasslet/settings.json`, `history.csv`, `rates.json`이 있고 `calc/`가 없으면 `calc/`로 **복사**(이동 아님), 원본은 한 릴리스 동안 남김.
- 패키지(기현님 2026-11-29): 모든 형식(deb/flatpak/snap/winget/zip)에서 `glasslet` → **`glasslet-suite` 하나**, 안에 앱별 실행파일. deb는 `Replaces/Conflicts: glasslet`, 옛 실행파일 이름 `glasslet`은 한 릴리스 동안 링크로 유지.
- 앱 ID가 바뀌면 고정된 작업표시줄 아이콘, 자동 시작 항목이 끊길 수 있음: CHANGELOG에 안내.

## glasslet-cli (자동화용, 기현님 2026-11-28)

명령줄 도구 하나(`glasslet-cli`)에 앱마다 하위 명령을 둔다. UI 의존성은 없다.

구조 원칙 (이 때문에 다른 앱 설계도 바뀜):
- 앱마다 로직은 UI 없는 core crate에 둔다: `glasslet-calc-core`, `glasslet-memo-core`, `glasslet-todo-core`, `glasslet-day-core`, `glasslet-clock-core`. GUI와 CLI가 같은 core를 쓴다.
- 저장 형식이 GUI와 CLI 사이의 약속이다. 형식에 버전 필드를 넣고 테스트로 고정한다.
- 동시 쓰기: 원자적 저장 + 잠금 파일. GUI는 파일 변경(mtime)을 보고 다시 읽는다. 켜진 GUI에 창 열기 같은 명령을 보내는 로컬 소켓 IPC는 나중에.
- 공통 옵션: `--json`(스크립트용 출력), `--config-dir`, 표준입력 읽기, 종료 코드 0 성공 / 1 오류 / 2 잘못된 사용법.
- 삭제는 데이터 폴더의 휴지통으로 이동하고 `restore`로 되돌린다. 영구 삭제는 `--purge`를 명시할 때만.
- 네트워크는 calc 환율 갱신만.

명령 예:
- `glasslet-cli calc "2^64+1"`, `calc unit 10 km mi`, `calc cur 100 USD KRW`, `calc radix ff --to 2`
- `memo new "내용" --tint ocean`, `memo ls`, `memo show ID`, `memo edit ID`, `memo rm ID`, `memo restore ID`
- `todo add "할 일" --due 2026-12-01 --list 업무`, `todo done ID`, `todo ls --today`
- `day add "회의" --at "2026-12-01 14:00" --for 1h`, `day ls --week`, `day import a.ics`, `day export`
- `clock alarm add 07:30 --days mon-fri`, `clock timer 25m`, `clock ls`

순서: 각 앱 단계에서 해당 하위 명령을 같이 낸다. 0단계에 `calc`가 먼저 나온다(엔진이 이미 core에 있어서 싸다).

## glasslet-memo 상세 (첫 앱, 기현님 2026-11-28)

기현님 요구: 리부팅해도 항상 그 자리, 검색 방식 혁신, 코르크판으로 시각화한 메모 묶음, 잠긴 메모 블러(자동 잠김 타이머), md 지원 토글.

### 코르크판 = "항상 그 자리"의 해법
- 보드 창 하나 안에 메모 카드를 붙인다. 위치는 보드 좌표로 저장하므로 Wayland·X11·Windows 어디서나 리부팅 후 정확히 그 자리.
- 보드 여러 개(묶음): 업무, 개인 등. 보드마다 배경(코르크, 글래스 틴트), 확대·이동, 카드 겹치기·스택.
- 카드 "떼어내기"(별도 창): glasslet처럼 XWayland로 띄워 위치·항상 위 복원(KDE/GNOME). 화면 밖이면 안으로 보정. 타일링 WM·순수 Wayland에서는 보드 안 위치만 보장. 1차에 포함.

### 검색
- 입력 즉시 보드 위에서 맞는 카드는 빛나고 나머지는 흐려짐(목록이 아니라 공간에서 찾기).
- 한글 초성 검색(ㄱㅎ → 기현), 오타 허용 퍼지 검색.
- 필터 문법: `#태그`, `@보드`, 색(틴트), 기간(`어제`, `지난주`, `11월`), `잠김`.
- 잠긴 메모 내용은 잠금을 풀기 전에는 검색하지 않음(제목만).

### 잠금
- 잠긴 카드는 블러로 그림. 클릭 → 암호 → 풀림.
- 자동 잠김: 마지막 편집 후 N분, 앱이 포커스 잃을 때, 화면 잠금 시(가능한 데스크톱에서).
- 블러만으로는 보안이 아님: 잠긴 메모는 디스크에도 암호화(Argon2 키 유도 + ChaCha20-Poly1305 류, 크기 측정 후 결정).
- 암호를 잊으면 복구 불가 → 처음 잠글 때 복구 키 발급·안내.

### md 토글
- 카드마다 원문 편집 ↔ 렌더링 보기. 계산기의 `StyledText`/`marked_md` 경로 재사용(제목, 굵게, 목록, 체크박스, 코드).
- 체크박스 `- [ ]`를 보기에서 클릭하면 원문도 바뀜(간단한 할일 대용).

### 저장 형식
- 메모 하나 = `.md` 파일 하나 + 앞머리(id, 보드, x, y, w, h, 틴트, 잠김, 만든·고친 시각, 형식 버전). 보드 = `boards.json`.
- 평문 파일이라 git·동기화 폴더·CLI에서 바로 다룰 수 있음.

### MVP 범위 제안
1차: 보드 1개 이상, 떼어내기 창(XWayland 위치 복원), 카드 추가·이동·크기·틴트, 자동 저장과 위치 복원, md 토글, 즉시 검색(공간 하이라이트 + 초성), 삭제 후 되돌리기, `glasslet-cli memo`.
2차: 잠금(암호화 + 블러 + 자동 잠김), 태그·필터 문법, 보드 여러 개 전환 화면, 스택.
3차: 기간 자연어, 보드 썸네일.

## 지원 플랫폼 (기현님 2026-11-28)
- 1급: Linux(KDE·GNOME, XWayland 우선)와 Windows. macOS는 CI와 릴리스 빌드에서 제외(기현님 2026-12-23, 시험할 수 없음). 앱 코드는 남기며 빌드도 보장하지 않음.
- Windows 체크리스트(모든 앱 공통, `glasslet-shell`에 둠):
  - 창 위치·항상 위: SetWindowPos로 됨. 모니터별 DPI가 달라도 위치가 맞게 저장(논리 좌표 + 모니터 식별), 화면 밖이면 보정.
  - 자동 시작(리부팅 후 그 자리): Windows는 시작프로그램 등록, Linux는 `~/.config/autostart/*.desktop`. 설정에서 켜고 끔.
  - 화면 잠금 시 자동 잠김: Windows는 세션 잠금 알림(WTS), Linux는 logind/화면보호기 D-Bus.
  - 알림(clock·day): Windows 토스트 알림, Linux freedesktop 알림.
  - 원자적 저장: 다른 프로세스가 파일을 열고 있으면 교체가 실패할 수 있어 재시도 처리. OneDrive 같은 동기화 폴더의 충돌 사본 감지.
  - 파일 이름: 메모 파일명은 id로(제목 아님) 만들어 금지 문자·대소문자 문제를 피함. 줄바꿈은 읽을 때 CRLF/LF 모두 허용.
  - CLI: `glasslet-cli.exe`, 콘솔 UTF-8 출력(한글), PowerShell에서 `--json` 파이프.
  - 선택: 창 뒤 블러는 KDE처럼 Windows도 DWM 효과(Acrylic/Mica)를 요청해 볼 수 있음. 안 되면 그려진 글래스 그대로.
- 테스트: Linux는 헤드리스 sway, Windows는 CI(windows-latest)에서 core·CLI 테스트 + 실기기 확인.

## 저장소·릴리스
- 저장소는 `from104/glasslet` 하나(모노레포).
- 버전은 앱마다 따로, 태그는 `calc-v0.3.0`, `memo-v0.1.0` 식.

## 순서와 MVP
0. 계산기에서 창 껍데기 분리 + 이름 변경 + 설정 이전 = glasslet-calc v0.3 (동작 변화 없음)
1. memo: 노트마다 작은 글래스 창, 노트별 틴트, 고정, 자동 저장(노트당 .md 하나), ≡ 메뉴(새 노트, 전체 목록, 삭제 후 되돌리기), 재시작 시 복원. Wayland는 위치 복원·항상 위 불가.
2. todo: 창 하나, 목록 여러 개, 추가·체크·삭제·순서, 마감일, 검색, JSON 저장.
3. clock: 시계, 알람, 타이머(스톱워치 겸용). 트레이 상주, 스위트 알림 허브. 상세는 [CLOCK-DESIGN.md](CLOCK-DESIGN.md).
4. day: 월·주 보기, 일정 CRUD, 로컬 .ics, 한국 공휴일. todo 마감일 읽어 표시는 파일 공유로. 구글 동기화는 나중.
5. files: 나중에.

## 정할 것
- clock를 day보다 먼저 할지 (알람 상주 구조를 day 알림도 재사용 가능)
