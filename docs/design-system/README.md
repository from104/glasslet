# Glasslet

> claude.ai 디자인 시스템(https://claude.ai/artifact/HXqr7hEnSxgu5ihxb2btk7)의 사본. 글꼴 파일은 `crates/glasslet-ui/ui/fonts/`, 앱 아이콘 원본은 `packaging/icons/`에 있다. 값이 코드와 다르면 코드가 맞다.

작고 가볍고 빠른 생산성 앱 다섯 개(Calc, Memo, Clock, Day, Todo)가 함께 쓰는 유리판 디자인. 원본은 저장소 `from104/glasslet`의 `crates/glasslet-ui/ui/base.slint`(Look, Tints, Motion, Ease)이며, 이 문서는 devel `963c473` 기준으로 그 값을 옮긴 것이다. 값이 다르면 코드가 맞다.

목표 순서: 예쁘게, 강력하게, 작게, 빠르게. 장애가 있는 사용자를 위해 만든다.

## 원칙

- **유리는 그린다.** 반투명 채움, 그라데이션, 방사형 빛 번짐으로 유리를 만든다. 컴포지터 블러에 기대지 않는다. 창은 진짜 투명(알파)이다.
- **색은 의미 토큰에서만.** 글자·베일·선·링은 `ink`(Look.fg)의 알파로 만든다. `#ffffff`를 직접 쓰지 않는다. 그래야 다크와 라이트가 같은 코드로 동작한다.
- **대비는 계산한다.** 투명 창 뒤 배경화면(흰색·검정 데스크톱)까지 넣어 WCAG 4.5:1을 맞춘다. 불투명도가 80% 아래로 내려가면 글자 뒤에 `plate`(유리색 판)를 채워 바탕을 80%까지 올린다. 보조 글자는 `Look.soft(a)`로 만들고 a는 0.34 아래로 내려가지 않는다. 고대비 설정이면 유리가 불투명해지고 잉크가 진해진다(7:1).
- **키는 한 글자.** 단축키는 가능하면 수정키 없는 한 글자. 시스템 고정 키(sticky keys)가 그대로 앱에 닿게 한다.
- **움직임은 짧고 튀지 않는다.** 아래 Motion 참고.

## 테마

두 테마: `dark`(기본, 유리 다크)와 `light`(스티키 메모 종이). 설정값 0은 데스크톱 색 구성(포털 color-scheme)을 따르고, 1은 라이트, 2는 다크다.

## 색

- 의미 토큰: `ink`, `ink-soft`, `on-solid`, `danger-ink`, `sat-ink`(토요일 파랑), `mark`(검색 일치), `edge`.
- 베일(ink의 알파): `veil-rest` 7%, `field` 8%, `field-focus` 14%, `hover` 18%, `line` 25%, `icon-soft` 63%, `focus-ring` 85%. `line`과 `veil-*`는 장식이라 4.5:1 대상이 아니다.
- 상태 채움: `toast-error`, `toast-warn`, `toast-ok`. 그 위 글자는 `on-solid`.

### 틴트 여섯 개

`autumn`, `forest`, `azalea`, `amethyst`, `ocean`, `grey`(Suite 공통, 이 순서). 각 틴트는 `-top`/`-bottom`(다크 유리 그라데이션), `-spot-a/b/c`(빛 번짐), `-accent`, `-note`(라이트 종이)를 가진다.

- 다크 유리: `linear-gradient(160deg, <t>-top, <t>-bottom)` 위에 spot 색의 방사형 번짐.
- 라이트 유리: 배경은 `<t>-note`, 아래쪽은 note를 4% 어둡게.
- `-accent`는 원값이다. 글자나 아이콘으로 쓸 때는 반드시 `Look.ink()`를 거친다. 다크에서는 색상(hue)을 지킨 채 OKLCH 명도를 0.72(불투명도가 낮으면 더 높게) 이상으로 올리고, 라이트에서는 어둡게 한다. `brighter`나 흰색 섞기는 다른 색상의 파스텔로 깨지므로 쓰지 않는다.

## 글꼴

- 본문: Noto Sans(모든 앱의 `default-font-family`). 실제 쓰는 크기는 12, 13px이 대부분이고 11, 14px이 그다음이다. 굵기는 400과 600.
- 숫자 표시: Glasslet LCD(자체 제작, 이탤릭 7세그먼트, OFL). Calc 결과와 Clock 숫자에 쓴다. 꺼진 세그먼트(`88:88`)를 옅게 깔고 그 위에 켠 숫자를 그린다.
- 코드 블록: monospace.

## 간격과 모서리

- 간격: 6px이 가장 흔하고, 그다음이 8px이다. 2, 4, 10, 12, 16, 20px 단계도 쓴다.
- 모서리: 단추와 카드는 12px, 입력 칸과 키는 10px, 토스트는 8px, 팝업 유리판은 16px, 말풍선은 6px이다. 타일(GlassTile)은 데스크톱 20px, 터치 26px이다.
- 그림자는 팝업과 타일, 시계판에만 쓴다(`shadow-popup`, 라이트는 `shadow-popup-light`).

## 창 크기와 배치

기기 종류가 아니라 지금 창의 크기로 배치를 정한다. 기준값은 `glasslet-ui`의 전역 `Layout`에 있고 앱마다 숫자를 적지 않는다.

| 창 | 조건 | 배치 |
| --- | --- | --- |
| 좁음 | 폭 600 미만 | 한 칸. 휴대폰 배치 |
| 중간 | 폭 600~839 | 두 칸. 옆 막대는 밀어서 여는 판 |
| 넓음 | 폭 840 이상(데스크톱의 Day·Todo는 880) | 두 칸과 옆 막대 |
| 낮음 | 보이는 높이 480 미만 | 머리줄을 줄이고 본문은 스크롤 |

- 두 칸 사이는 세로선 1px(`ink` 15%)이다. 칸 안의 여백은 한 칸일 때와 같다.
- Clock: 탭이 없다. 첫 화면은 시계 타일과 다음 알람·타이머·스톱워치·세계 시계 타일이고, 타일을 누르면 그 화면으로 간다. 넓은 창에서는 첫 화면이 왼쪽에 남고 고른 화면이 오른쪽에 뜬다. 세로로 긴 창에서는 첫 화면이 위로 간다. 반쯤 접은 자세에서는 시계 타일만 접힘선 위에 있다. 낮고 넓은 칸에서는 시계 타일이 왼쪽, 작은 타일이 오른쪽이다.
- Memo: 왼쪽 목록은 폭의 38%(260~360px), 오른쪽은 고른 메모. 고른 줄은 틴트로 채운다.
- 넓은 터치 창의 Calc·Day·Todo는 데스크톱의 넓은 창과 같은 배치다. 창 단추(고정·최소화·닫기)만 없고, 단추는 손가락 크기다. Day는 보기를 고르기 전까지 월 보기로 연다.
- 넓은 창의 추가·설정 창은 가운데 대화 상자(ModalDialog)로 연다.
- 배치가 바뀌면 칸의 자리와 너비는 `move`, 나타나고 사라지는 칸은 `pop`으로 움직인다.
- 반쯤 접은 화면에서는 접힘선 위에 글과 단추를 두지 않는다. Clock과 Calc는 접힘선 위에 보는 것을, 아래에 누르는 것을 둔다.
- 손가락으로 누르는 새 단추와 줄은 48px 이상이다.

## Motion (Slint 전역, 토큰 파일 밖)

모든 `animate`는 여기서 길이와 곡선을 가져온다. 숫자를 직접 쓰지 않는다.

| 토큰 | 길이 | 쓰는 곳 |
| --- | --- | --- |
| press | 70ms | 키 눌림, 토글 손잡이 |
| hover | 110ms | 마우스오버, 포커스 링, 색 변화 |
| pop | 150ms | 팝업·메뉴·말풍선·토스트·대화 상자 등장과 퇴장 |
| move | 220ms | 페이지·패널·분할·탭·목록 이동 |
| calm | 280ms | 유리 틴트나 밝기 변화 |

곡선: `out` = cubic-bezier(0.2, 0.8, 0.2, 1), `both` = cubic-bezier(0.4, 0, 0.2, 1). 튕기는 움직임은 쓰지 않는다. 앱 설정에서 애니메이션을 끄면 모두 0이 된다. 데스크톱의 동작 줄이기 설정이 켜져 있으면 이동(`move`, 거리 배수 `shift`)만 멈추고 짧은 페이드와 색 변화는 남긴다.

## 아이콘

- 앱 아이콘 다섯 개: 에셋 그룹 Icons(원본 `packaging/icons/`).
- UI 아이콘 81개: Icon 컴포넌트. 24 × 24 경로이며 14~18px로 그린다. 채움색은 `ink`, 그 알파 단계, 또는 `Look.ink(accent)`만 쓴다.

## 컴포넌트

원본은 `glasslet-ui/ui/*.slint`이다. 여기 실린 것은 Slint 컴포넌트를 HTML과 CSS로 옮긴 참고용 견본이다(`components/bundle.css`의 `gl-` 클래스, `Glasslet.<이름>()`이 견본 마크업을 돌려준다). 틴트는 `.gl-tint-<이름>`으로 고른다.

- Surfaces: GlassPanel, GlassTile, TitleBar
- Actions: WindowButton, HeadButton, BarButton, IconButton, SmallButton
- Inputs: SearchField, Picker, Swatch, ColourBar, Switch, Chip
- Overlays: PopupMenu, ConfirmDialog, ModalDialog, TipsDialog, KeyTooltip, ToastStack
- Data: MiniMonth, ClockFace, FlipClock, LcdDisplay, TimeKeypad
- Layout: SettingsPage, KeyFocus, ScrollHint
- Media: Icon

싣지 않은 것: 동작만 있고 모양이 없는 MoveHandle, ResizeEdges, Appear, Scrim(대화 상자 설명에 포함), 휴대폰 전용 PhoneButton과 PhoneTitle, DatePicker(MiniMonth를 대화 상자에 넣은 것), Ring, PanelIcon, WindowMenu, DocPage, MadeWithSlint 로고.

CSS로 옮기면서 근사한 것: `Look.ink`는 `oklch(from …)`로 흉내 냈다(다크: 명도 하한 0.72, 라이트: 명도 × 0.6). 불투명도에 따라 잉크가 진해지는 계산(`thin`, `plate`)과 고대비 모드는 옮기지 않았다. 정확한 값은 Slint 쪽이 기준이다.
