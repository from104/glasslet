[English](PLAN-0.4.1-en.md)

# 0.4.1 계획: 접근성, 앱 사이 일관성, 짧은 팁

2026-12-12. ROADMAP "0.4.0 이후 과제" 중 세 가지를 이 순서로 끝까지 한다(기현님 승인). 패키지 저장소 등록은 이 판의 범위가 아니다.

1. 다섯 앱(Calc, Memo, Day, Todo, Clock)의 접근성 검증과 보완. 데스크톱(Linux Qt 백엔드, Windows winit)과 Android.
2. 앱 사이 UI·UX 일관성. 특히 Android.
3. Calc 외 앱에 짧은 팁.

단계가 끝날 때마다 devel에 병합하고, deb와 Flatpak을 설치해 확인한다. Windows 패키지는 요청이 있을 때만 만든다.

## 1. 접근성

README는 장애인이 쓸 수 있다고 말한다. 그 말을 검증 가능한 기준으로 바꾼다. 기준은 WCAG 2.2 AA를 데스크톱·모바일 앱에 옮긴 것이다(WCAG2ICT 해석).

### 1.1 기준

| 항목 | 기준 | 확인 방법 |
|---|---|---|
| 이름과 역할 | 누를 수 있거나 초점을 받는 모든 요소에 이름과 역할. 상태가 있는 단추는 상태를 말함("항상 위, 켜짐") | AT-SPI 덤프(`tools/a11y`), Android `uiautomator dump` |
| 장식 숨김 | 아이콘 글리프·장식 글자는 접근성 트리에서 빠짐(이름 없는 `label` 0개) | AT-SPI 덤프 |
| 키보드 | 모든 기능을 키보드만으로. 초점이 갇히지 않음. Escape로 팝업을 닫음 | 헤드리스 sway에서 `wtype`, 화면마다 |
| 초점 표시 | 초점 받은 요소가 눈에 보임. 테두리 대비 3:1 이상 | `grim` 화면, 틴트 6 × 밝기 2 |
| 대비 | 본문 4.5:1, 큰 글자·아이콘 3:1. 가장 낮은 유리 불투명도에서 흰 바탕과 검은 바탕 둘 다 | 대비 계산 스크립트(Look 토큰) + 화면 표본 |
| 글자 크기 | 시스템 글자 배율을 따름. 200%까지 잘림·겹침 없음(Android), 데스크톱은 GNOME 배율 | 헤드리스, 에뮬레이터 `font_scale` |
| 움직임 줄이기 | 이미 함(0.3.0). 다섯 앱 모두 `Motion`을 거치는지 재확인 | 코드 검색, 화면 |
| 스크린 리더 낭독 | 결과·토스트·오류가 낭독됨(`accessible-live-region`) | AT-SPI 이벤트, Orca, TalkBack |
| 시스템 기능 | 고정 키, IME 조합, 시스템 확대가 앱에 닿음. 앱 안 대체물 금지 | 기존 UI-CHECKLIST §4 |

### 1.2 지금 상태 (2026-12-12 측정)

- **Linux AT-SPI는 동작한다.** `tools/a11y/session.sh`(격리 세션 + 사설 a11y 버스 + 헤드리스 sway)에서 다섯 앱 모두 트리가 나온다. 첫 화면의 이름 없는 조작 요소: Calc 4, Memo 2, Day 5, Todo 2, Clock 2(대부분 `list`와 `text`). 이름 없는 `label`(아이콘 글리프)이 Calc 16, Memo 8, Day 120, Todo 27, Clock 15개로, 스크린 리더가 빈 항목을 읽는다.
- **Android.** 다섯 앱 모두 slint의 `accessibility` 기능을 켰고, 포크(`fidderr/slint` 4cffa749dc)의 AccessKit 기반 다리가 TalkBack에 트리를 넘긴다. 이름이 실제로 나오는지는 `uiautomator dump`로 아직 재지 않았다.
- **글자 배율.** 데스크톱은 GNOME `text-scaling-factor`를 창 배율에서 일부러 뺀다(31c9a40: Flatpak 창이 1.25배 커지던 문제). 글자만 키우는 길은 없다. Android는 고정 1.3배(ac64ce2)이고 시스템 글자 크기를 읽지 않는다.
- **Orca·NVDA 실청취**는 미확인(ROADMAP "접근성" 절).
- 첫 화면만 본 수치다. 대화상자·설정·목록 화면은 1.3에서 화면마다 연다.

### 1.3 할 일

1. **도구.** `tools/a11y/`: `session.sh`, `atspi-dump.py`(`--issues`), `audit.sh`. 화면을 여는 키 열을 앱마다 적어 대화상자까지 덤프한다. 결과는 `target/a11y/`(커밋 안 함).
2. **이름·역할 채우기.** 이름 없는 `list`·`text`·조작 요소에 `accessible-label`. 공용 부품(`glasslet-ui`)에서 먼저 고쳐 다섯 앱에 함께 닿게 한다.
3. **장식 숨김.** 아이콘 글리프 `Text`에 `accessible-role: none`. 공용 아이콘 부품에서 한 번에.
4. **키보드 순회.** 앱마다 Tab/Shift+Tab과 화살표로 모든 조작 요소에 닿는지, 팝업에서 초점이 갇히거나 사라지지 않는지. 초점이 닿지 않는 `TouchArea`는 `FocusScope` 공용 부품으로 감싼다.
5. **초점 표시.** `KeyFocus` 테두리의 대비를 틴트 6 × 밝기 2에서 재고 3:1 미만이면 토큰을 고친다.
6. **대비.** `tools/a11y/contrast.py`: Look의 잉크(`fg.with-alpha(a)`)·위험색·강조색을 각 틴트의 유리색 위에, 최소 불투명도에서 흰/검은 바탕에 합성해 대비를 계산한다. 미달 토큰을 고친다.
7. **Android 접근성.** 에뮬레이터에서 다섯 앱을 `uiautomator dump`로 덤프해 이름 없는 조작 요소를 찾는다. TalkBack 실기기(A35) 청취는 기현님 확인 항목.
8. **글자 배율.** Android: `Configuration.fontScale`을 읽어 지금의 1.3배 대신 기본 × 시스템 배율로. 200%에서 잘림 점검. 데스크톱: GNOME 배율은 따르지 않는다(1.4).
9. **낭독.** 토스트·오류·결과의 `accessible-live-region`을 다섯 앱에서 확인. Orca로 실제 낭독은 사설 버스에서 Orca를 띄워 시험하고, 실패하면 기현님 확인 항목으로 남긴다.
10. **Windows.** winit + AccessKit(UIA). 코드가 같으므로 Linux에서 고친 것이 그대로 간다. 실기 NVDA 확인은 Windows 빌드 요청이 있을 때.

### 1.4 결정

- **데스크톱 글자 배율.** GNOME "큰 글자"(1.25)를 따르면 같은 창에서 글자만 커진다. 기현님 데스크톱이 1.25이므로 지금 보는 글자가 커진다. 제안: 앱 설정에 "글자 크기"(시스템 따름 / 100% / 125% / 150%)를 두고 기본은 "시스템 따름"이 아니라 100%로 시작해 지금 모양을 지킨다. 결정(기현님, 2026-12-12): 데스크톱 글자 배율은 따르지 않는다. 0.4.1에서 바꾸지 않는다.

### 1.5 결과 (1단계 종료)

- **이름·역할.** 조작 요소 안 캡션은 숨기고 행·필드·메뉴에 이름. 남은 `slint-lint` 경고 3건은 `glasslet-ui/ui/time.slint`의 시계판·칩·키패드(부모 이름이 숨긴 글자를 담지 않음).
- **키보드.** Menu 키와 Shift+F10이 다섯 앱에서 우클릭 메뉴를 연다. Calc 팁 창은 Tab·Shift+Tab을 가두고 뒤 계산기로 키를 넘기지 않는다.
- **초점 따라가기.** 화면낭독기 초점이 목록 커서를 따라간다(`accessible-delegate-focus`). Clock 알람, Memo 목록, Todo 목록, Day 월 칸과 시간 칸. 페이지가 열렸거나 행이 안 보이면 위임하지 않는다.
- **Qt 백엔드 패치.** 숨은 항목 제외, 활성 창에 한해 첫 연결 때 초점 알림, 실시간 영역 낭독(`QAccessibleAnnouncementEvent`, Qt 6.8 이상).
- **대비.** 보조 글자는 `Look.soft`, 강조 글자는 `Look.ink`/`lift`. 불투명 유리에서 4.5:1(`contrast.py` 통과). 기본 불투명도(0.78~0.88)와 흰 바탕에서는 일부가 4.5:1 미만이고 데스크톱 고대비(포털 `contrast`, Windows `SPI_GETHIGHCONTRAST`, `GLASSLET_SYSTEM_CONTRAST`)를 켜면 유리가 불투명해진다. 빛 반점 위 대비는 `--spots`로 따로 본다.
- **낭독.** Calc 결과와 토스트가 한 번씩 낭독된다(AT-SPI `announcement` 이벤트 확인).
- **Android.** Todo APK를 에뮬레이터에서 `uiautomator dump`: TalkBack을 켜면 조작 요소 전부 이름이 있다. 접근성 서비스가 꺼진 채 앱이 시작되면 트리가 비어 있다(AccessKit이 켜질 때 만든다). 휴대폰 글자 크기는 시작할 때 한 번 읽는다(1.3 × 배율, 0.85~2.0).
- **미확인.** Orca·NVDA·TalkBack 실청취, Windows 고대비 실기, Android 200% 잘림 전수, 다른 네 APK 덤프.
- **미룸.** Clock 타이머·스톱워치 탭의 Menu 키는 목록 메뉴를 연다(행 커서가 없다). Android 글자 크기 실행 중 변경은 앱을 다시 열어야 반영된다.

## 2. 앱 사이 일관성

1. **목록 만들기.** 다섯 앱의 같은 역할 부품을 표로: 제목 막대, ≡ 메뉴, 설정 패널, 동기화 블록, 확인 대화상자, 토스트, 빈 화면, 검색 칸, 뒤로 가기(Android), 단축키 도움말. 앱마다 다른 곳을 적는다.
2. **공용으로 옮기기.** 다른 곳은 `glasslet-ui`의 한 부품으로 모은다. 앱 고유 동작은 속성으로.
3. **Android.** 시스템 뒤로 가기가 모든 화면에서 한 단계 닫음, 상단 막대 높이·여백·글자 크기, 긴 누름, 가장자리 여백(edge-to-edge), 키보드가 칸을 가리지 않음. 다섯 APK를 에뮬레이터에서 같은 순서로 찍어 나란히 비교한다.
4. 기준은 `docs/UX-GUIDELINES.md`에 반영한다.

## 3. 짧은 팁

1. Calc의 팁 대화상자(F5, ≡ 메뉴, 시작 시 체크박스)를 `glasslet-ui` 공용 부품으로 옮긴다.
2. Memo, Clock, Day, Todo에 앱마다 6~10개, 한/영. 내용은 실제 단축키와 숨은 동작(한 키 조작, 고정 키, 보드, 동기화 등)에서 고른다. 합쇼체.
3. 기본값: 처음 실행 때만 한 번 열고, 이후는 F5와 ≡ 메뉴. Calc의 `showTips`와 같은 설정 이름 규칙.
4. Android도 같은 대화상자(≡ 메뉴에서).

## 4. 검증과 병합

- 경고 0(DEVELOP.md "경고"), `cargo test` 전체.
- 단계마다 화면 자체 점검(UI-CHECKLIST), 틴트·밝기 표본.
- deb와 Flatpak을 만들어 설치하고 설치본으로 `tools/a11y/audit.sh`를 다시 돌린다.
- agy가 계획과 완료 작업을 교차 검토한다. 어려운 판단은 advisor.
- 단계마다 devel 병합, CHANGELOG(명사형), ROADMAP 체크.
