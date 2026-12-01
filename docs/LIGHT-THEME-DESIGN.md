# Glasslet 라이트 테마 설계 (구현됨 2026-12-01)

기준 문서: [SUITE-PLAN.md](SUITE-PLAN.md). 대상: 공유 크레이트 `glasslet-ui`·`glasslet-shell`과 모든 앱(Calc, Memo, 이후 Clock).
상태: 기현님 승인(2026-12-01, 9절 세 가지 모두 추천대로). 구현과 설계가 다른 점은 10절.

## 0. 결론
- **가능하다.** 추가 의존성 없이, 크기 증가도 거의 없이 된다. Slint 1.19의 winit 백엔드는 리눅스에서 xdg-desktop-portal(`org.freedesktop.appearance` `color-scheme`)을 이미 읽고(`i-slint-backend-winit-1.19.1/xdg_desktop_settings.rs`), 그에 쓰는 `zbus`는 accesskit 때문에 이미 바이너리에 들어 있다.
- **진짜 일은 색을 바꾸는 것이 아니라 색을 이름 붙이는 것이다.** 지금 `.slint`에 흰색 리터럴 256개, 검정 32개가 박혀 있다(밝은 글래스 위에선 거의 다 안 보이게 됨). 이것을 공유 전역 하나의 **의미 토큰**으로 옮기면, 라이트는 그 토큰의 두 번째 값 묶음일 뿐이다.
- **추천 모델: QCalc와 같은 `자동 / 라이트 / 다크` 3단, 기본은 자동(시스템 따라감).** QCalc의 `themesStore.darkMode`('system'|'light'|'dark', 기본 'system', `Alt+d`로 순환)를 그대로 옮긴다.
- 라이트는 틴트를 늘리는 게 아니라 **틴트와 직교하는 축**이다. 13개 틴트 각각에 라이트 짝이 생긴다.

## 1. 지금 구조 (2026-12-01 devel `c11effa` 기준)
| 위치 | 내용 |
|---|---|
| `glasslet-ui/ui/base.slint` `Tint`, `Tints.all` | 틴트 13개: `top`·`bottom`(글래스 그라데이션), `spot-a/b/c`(빛 번짐), `accent`. 전부 어두운 색 |
| `glasslet-ui/ui/shell.slint` `GlassPanel` | 글래스 = 틴트 그라데이션 × `glass-alpha` + 빛 번짐 3개 + 테두리 `#ffffff3d` |
| 각 `.slint` (10개 파일) | 글자·아이콘·호버·눌림·선택·구분선·포커스 링을 `#ffffffXX`로 직접 씀 |
| Rust | 검색 강조 `#ffd54f` 2곳(`glasslet-calc/src/main.rs:295`, `glasslet-memo/src/view.rs:118`), Memo `md_lines`는 글자색을 인자로 받음 |
| 저장 | Calc는 틴트를 **인덱스**(`prefs.tint`, `rem_euclid(13)`)로, 이름 목록은 `calc-core/format.rs` `TINTS`에 중복. Memo는 **이름**으로. 불투명도 단계 `GLASS_OPACITY = [100, 90, 78, 65, 50]` |

리터럴 분포(흰색·검정·기타 hex, 대략): `shell.slint` 60, `memo.slint` 43, `pages.slint` 37, `memo/parts.slint` 29, `calc/app.slint` 27, `list.slint` 23, `history.slint` 18, `board.slint` 17, `base.slint` 15(대부분 틴트), `calc/parts.slint` 7.

## 2. 의미 토큰 (`glasslet-ui/ui/base.slint`에 `Look` 전역 하나)
흰 리터럴을 쓰임새로 묶으면 아래 정도로 줄어든다. 다크 값은 **지금 쓰는 값 그대로**라서 1단계는 화면이 1픽셀도 안 바뀌어야 한다.

| 토큰 | 쓰임 | 다크(현재) | 라이트(제안) |
|---|---|---|---|
| `ink` | 본문 글자·아이콘 | `#ffffff` | `#1b1530`(틴트별로 살짝 물든 짙은 남색) |
| `ink-2` | 보조 글자(캡션, 결과 아래 식) | `#ffffffb3` | `ink` 72% |
| `ink-3` | 흐린 글자(자리표시, 비활성) | `#ffffff73` | `ink` 50% |
| `veil-hover` / `veil-press` / `veil-sel` | 호버·눌림·선택 덮개 | 흰 7% / 14~20% / 12% | **검정** 5% / 10% / 8% |
| `line` | 창 테두리 | `#ffffff3d` | 흰 70% + 바깥 `ink` 12% 한 줄 |
| `divider` | 구분선 | 흰 10~12% | `ink` 10% |
| `ring` | 키 포커스 링(`KeyFocus.ring`) | `#ffffffd9` | `accent`를 짙게 한 색 |
| `mark` | 검색 강조 | `#ffd54f` | `#b26a00`(밝은 글래스 위 대비 3.7) |
| `danger` / `ok` / `warn` | 지우기·오류, 성공, 경고 | `#ff5f6d`, `#2e7d32`, `#ef6c00` 계열 | 같은 색상의 짙은 판 |
| `shadow` | 팝업 그림자 | 검정 | 검정, 더 옅게 |

메모지 색은 **물건의 색**이라 모드에 따라 안 바꾼다. Rust의 `#ffd54f` 두 곳은 `Look.mark`를 Rust에서 읽어 쓰게 한다.

## 3. 라이트 틴트
- `Tint` 구조체는 그대로 두고 **`Tints.light` 배열을 같은 순서로** 하나 더 둔다. 인덱스로 저장하는 Calc도, 이름으로 저장하는 Memo도 저장 형식이 안 바뀐다. 창은 `Look.dark ? Tints.all[i] : Tints.light[i]`를 쓴다.
- 만드는 규칙(한 번 계산해 리터럴로 박음, 런타임 계산 없음): `top`·`bottom`은 원래 색상(hue)을 유지하고 명도 95~97%, 채도 낮게. 빛 번짐 `spot-*`은 원래 색을 쓰되 알파를 절반(0.55→0.28 등)으로, 밝은 바탕에선 진한 번짐이 얼룩처럼 보이기 때문. `accent`는 밝은 글래스 위에서 대비 3:1 이상이 되도록 짙게.
- 예: aurora 라이트 = `top #f3eefc`, `bottom #e8f6f8`, 번짐 `#b44be0`·`#1ec8d2`·`#f05096` 알파 0.28/0.22/0.18, `accent #0e7f99`.
- `highcontrast` 라이트 = 흰 바탕, 검정 글자, 짙은 파랑 강조(`#0033cc`). 노란 강조는 흰 바탕에서 안 보이므로 바꾼다.
- 노란 마우스오버 풍선(`Tip` kind 0)은 두 모드에서 그대로 둔다(노란 바탕에 짙은 글자라 이미 양쪽에서 읽힌다).

## 4. 대비 계산 (WCAG, 블러 없는 진짜 투명 창이라 배경화면까지 넣어 계산)
글래스 색 × 불투명도 + 배경화면(흰 `#fff` 또는 검정 `#000`) 위의 본문 글자 대비. 4.5 이상이 본문 기준.

| 경우 | 불투명도 100 | 78 | 50 |
|---|---|---|---|
| 지금(다크 aurora, 흰 글자) · 흰 배경화면 | 15.9 | 8.0 | **3.3** |
| 지금 · 검정 배경화면 | 15.9 | 17.4 | 19.0 |
| 지금 보조 글자(흰 70%) · 흰 배경화면 | 8.3 | 4.9 | **2.4** |
| 라이트(`#f3eefc`, `ink #1b1530`) · 흰 배경화면 | 15.4 | 15.9 | 16.5 |
| 라이트 · 검정 배경화면 | 15.4 | 9.2 | **4.0** |
| 라이트 보조 글자(ink 65%) · 검정 배경화면 | 5.2 | 4.1 | **2.6** |

읽는 법:
- 두 모드는 거울상이다. **다크 글래스는 밝은 배경화면에서, 라이트 글래스는 어두운 배경화면에서** 낮은 불투명도일 때 무너진다. 지금 밝은 배경화면에서 50%로 쓰면 이미 보조 글자가 2.4다.
- 그래서 라이트 모드의 진짜 이득은 "시스템이 밝을 때 배경화면도 대개 밝다"는 데 있다. 자동 모드가 그 경우를 맞춰 준다.
- 제안: 불투명도는 모드와 상관없이 같은 설정을 쓰되, **50% 단계에서는 글자 뒤에만 옅은 판(글래스 색 30%)을 한 장 더 깐다**(결과 줄, 메모 본문). 배경화면을 모르는 채로 바닥을 4.5 근처로 끌어올리는 가장 싼 방법이다. 이것은 다크에도 같이 이득이므로 라이트와 별개로 받아들일지 정할 수 있다(결정 3).
- 테두리 `#ffffff3d`는 밝은 글래스 위에서 대비 1.03, 즉 사라진다. 라이트는 안쪽 흰 줄 + 바깥 `ink` 12% 줄 두 겹으로 창의 윤곽을 살린다.

## 5. 시스템 따라가기와 수동 설정
- **읽기:** Slint는 포털의 `color-scheme`을 읽어 내부 컨텍스트에 넣고 변경도 지켜본다(`xdg_desktop_settings.rs` `watch`). 이 경로는 OS 조건(`not windows/apple/wasm/android`)으로만 켜지므로 Wayland·X11 둘 다 해당한다(winit의 X11 `theme()`은 `None`이지만 이 경로와 무관). `.slint`에서는 `Palette.color-scheme`(std-widgets)으로 읽는다. 이 기계의 지금 값은 `prefer-dark`.
- **쓰기:** `Look` 전역에 `in property <int> mode`(0 자동, 1 라이트, 2 다크)를 두고 `out property <bool> dark: mode == 0 ? Palette.color-scheme != ColorScheme.light : mode == 2;`. 포털이 없거나 값을 못 읽으면(`unknown`) 다크(지금 모습)로 남는다.
- **저장:** 처음엔 스위트 공통 설정 하나로 했다가, 2026-12-01부터 **앱마다 따로** 둔다(아래 「앱마다 따로」).
- **바꾸는 길:** 각 앱 설정 화면과 창 메뉴(틴트 옆)에 "밝기: 자동/라이트/다크" 한 줄. 키는 결정 1.
- **바뀔 때:** 틴트 바꿀 때처럼 280ms로 부드럽게(`Motion.on`이 꺼지면 즉시).

## 6. 크기·성능
- 새 크레이트 없음. `std-widgets`의 `Palette`를 가져오면 그 스타일 전역이 조금 붙을 수 있다. 1단계 뒤 `target/release/glasslet-calc` 크기를 재고, 늘어나면 Rust 쪽에서 포털 값을 받아 `Look.mode`에 넣는 길로 바꾼다(`zbus`는 이미 있음).
- 색 계산은 모두 컴파일 때 리터럴이고, 런타임은 `bool` 하나로 갈린다.

## 7. 단계
1. **토큰화(화면 변화 0):** `Look` 전역을 만들고 다크 값만 채운 뒤, 10개 파일의 리터럴을 토큰으로 바꾼다. 앱별 한 커밋. 바꾸기 전후 헤드리스 스크린샷이 픽셀 단위로 같아야 통과.
2. **라이트 값 + 모드:** `Tints.light` 13개, 토큰 라이트 값, 모드 설정·저장·메뉴, 포털 추종.
3. **다듬기:** 앱별로 라이트에서 어색한 곳(Calc 키패드 버튼 면, Memo 렌더의 코드·인용 바탕, 표 선) 손보기. `docs/UI-CHECKLIST.md`에 "두 모드에서 확인" 항목 추가.

다른 스레드가 `devel`에 Memo를 계속 커밋 중이므로 1단계는 Memo 파일을 마지막에, 그쪽 작업이 쉬는 때에 한다.

## 8. 검증 계획
- 헤드리스 sway 두 벌: 배경 `output * bg #ffffff solid_color`와 `#000000`(스크래치 설정 파일, 사용자 데스크톱 무관). 각 모드 × 불투명도 100/50 × Calc·Memo 스크린샷.
- 스크린샷에서 글자 픽셀과 바로 뒤 글래스 픽셀을 뽑아 대비를 계산해 4절 표와 맞춘다.
- 시스템 추종은 **사용자의 `gsettings`를 건드리지 않고** 확인한다: `dbus-run-session` 안에 가짜 `org.freedesktop.portal.Settings`(작은 스크립트)를 띄워 `color-scheme`을 1↔2로 바꾸며 창이 따라오는지 본다. 미확인: 이 방식으로 Slint가 실제로 값을 받는지는 구현 때 처음 확인한다.

## 9. 기현님이 정할 것
1. **모드 바꾸는 키.** 추천: QCalc처럼 `Alt+d`(고정키로 동작, `OsModifiers` 경유) + 메뉴 항목. 한 글자 키는 Calc에서 `d`가 16진 숫자라 비어 있는 글자를 찾아야 한다.
2. **모드를 스위트 공통으로 할지 앱마다 따로 할지.** 처음엔 공통으로 했고, 2026-12-01 기현님 결정으로 **앱마다 따로**로 바꿨다.
3. **50% 불투명도에서 글자 뒤 옅은 판.** 추천: 넣는다(지금 다크도 밝은 배경화면에서 대비 2.4~3.3이라 같이 고쳐짐).

## 10. 구현 메모 (2026-12-01)
- **토큰:** `glasslet-ui/ui/base.slint`의 `Look` 전역. `fg`(흰 리터럴 자리, 알파는 `.with-alpha`), `on-solid`(색이 꽉 찬 알림 위 흰 글자), `danger-ink`, `mark`, `edge`, `plate`, 함수 `pale`(틴트 글래스색), `well`(움푹한 칸), `lift`/`ink`(강조색 글자), `sink`. **새 색은 `#ffffff`가 아니라 이 토큰으로 쓴다.**
- **라이트 틴트:** 3절의 `Tints.light` 배열 대신 `Look.pale(c) = #ffffff.mix(c, 0.88)`로 틴트마다 계산한다. 저장 형식이 안 바뀌고, 앞으로 틴트를 더해도 짝을 따로 만들 필요가 없다. 빛 번짐은 라이트에서 절반.
- **강조색 글자:** 라이트에서 `darker(0.9)`(HSV 명도 ÷ 1.9). 다크는 예전 그대로 `brighter(n)`.
- **시스템 따라가기:** `std-widgets`의 `Palette`는 쓰지 않는다. 가져오는 것만으로 0.5 MB 가까이 늘어서, 포털을 `glasslet-shell/src/look.rs`가 직접 읽는다(zbus는 accesskit 때문에 이미 바이너리에 있음). 첫 화면 전에 최대 150 ms 기다려 처음부터 맞는 색으로 뜬다. 테스트용 `GLASSLET_SYSTEM_LOOK=light|dark`.
- **앱마다 따로 (2026-12-01, 기현님):** 각 앱 설정 폴더의 `look` 파일(`calc/look`, `memo/look`; `auto`/`light`/`dark`). `look::follow("calc", …)`처럼 앱 이름을 넘긴다. Alt+D와 설정의 "밝기" 줄은 그 앱만 바꾼다. 같은 앱의 다른 창(Calc 두 개 등)은 파일 시각을 보고 1초 안에 따라온다.
- **옮겨 오기:** 자기 `look`이 없는 앱은 처음 뜰 때 예전 공통 파일(설정 폴더 루트의 `look`)의 값을 한 번 복사해 시작한다. 공통 파일은 지우지 않는다(새 앱 Clock도 같은 값에서 시작하도록). 테스트: `look::tests::own_file_starts_from_the_shared_one`.
- **키:** Calc·Memo 모든 창에서 `Alt+D`(Memo는 입력란보다 먼저 받도록 `capture-key-pressed`). 설정 화면에 "밝기" 줄.
- **옅은 판:** `Look.plate`. 불투명도 80% 이상에서는 없고 50%에서 0.55. Calc 키·표시창, Memo 본문에 깔았다.
- **측정(헤드리스, 불투명도 50%):** Calc 키 글자 대비 다크·흰 배경화면 2.68→5.75, 라이트·검정 배경화면 3.16→6.62. 표시창 숫자 다크·흰 7.59, 라이트·흰 6.06, 라이트·검정 4.84, 다크·검정 15.7.
- **다크 그대로인지:** HEAD와 픽셀 비교. 100%에서 최대 차이 2/255(반올림), 78%는 옅은 판 때문에 최대 5/255, 50%는 의도한 변화.
- **크기:** Calc 15,776,416 → 15,846,944 B(+70 KB).
- **미확인:** 실제 데스크톱에서 GNOME 밝기를 바꿀 때 따라오는지(포털 신호). 헤드리스에선 환경변수로만 확인했다. Memo 창은 헤드리스에서 처음에 키 포커스가 없어 한 번 눌러야 `Alt+D`가 들어간다(이전부터 그랬음).

## 11. 스티커 메모 종이 (기현님 2026-12-01)
- 라이트의 바탕은 틴트를 하얗게 바랜 색이 아니라 **Windows 스티커 메모 색**(명도·채도·색조 그대로)이다. `Tint.note`, `Look.paper(c, note)`.
  노랑 `#fff7d1`, 초록 `#e4f9e0`, 분홍 `#ffe4f1`, 보라 `#f2e6ff`, 파랑 `#e2f1ff`, 회색 `#f3f2f1`.
  짝: autumn·ember → 노랑, forest·default·lagoon → 초록, azalea → 분홍, amethyst·aurora → 보라, ocean·dusk → 파랑, slate → 회색, grey → 조금 짙은 회색 `#ebeae8`(스티커 메모의 차콜은 어두운 색이라 라이트에 맞지 않아 뺐다), highcontrast → 흰색.
- 빛 번짐은 라이트에서 끈다(종이는 평평). 동심원을 잠깐 넣었다가 기현님 지시로 뺐다(2026-12-01).

## 12. 틴트 여섯 개로 통일 (2026-12-01, 기현님)

- Calc와 Memo가 같은 여섯 틴트를 쓴다: autumn·forest·azalea·amethyst·ocean·grey. 회색 계열(slate·grey)은 grey 하나로 합쳤다.
- 이름 목록은 `glasslet_shell::tint::TINTS` 한 곳, 색은 `Tints.all`(base.slint) 한 곳. 순서가 같다(Calc는 색인으로 고른다).
- 없어진 틴트는 라이트 종이 색이 같던 틴트로 옮긴다(`tint::canonical`): aurora→amethyst, ember→autumn, lagoon·default→forest, dusk→ocean, slate·highcontrast→grey. 위 §11의 aurora·highcontrast 예시는 기록으로만 남는다.
- Calc는 이제 틴트를 이름으로 저장한다(`glasslet.tint: "ocean"`). 예전 파일의 숫자는 옛 13개 순서로 읽어 옮긴다. 새 Calc는 아이콘 색인 amethyst로 시작한다.
- 고대비 틴트도 빠졌다. 고대비가 필요하면 데스크톱 고대비 설정을 따르게 하는 것이 맞다(앱 안 대체물 금지 원칙).
