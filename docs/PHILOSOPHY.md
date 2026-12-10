# Glasslet Suite가 지키는 것

2026-12-06 기현님과 정한 내용이다. 새 기능을 넣을지, 시험을 어디까지 할지, 문서를 어떻게 쓸지 헷갈리면 이 문서부터 본다. 자세한 규칙은 각 줄에 걸린 문서에 있다.

## 철학

1. **내가 매일 쓰는 작고 빠른 도구.** 남들이 많이 쓰느냐보다 내가 실제로 쓰느냐로 고른다. 웹 엔진은 넣지 않고, 의존성이나 글꼴을 더하면 실행 파일 크기부터 잰다.
2. **유리처럼 맑고 조용한 화면.** 다섯 앱이 같은 유리 질감과 색조 여섯 가지(autumn, forest, azalea, amethyst, ocean, grey)를 쓴다. 유리는 앱이 직접 그린다. 컴포지터 블러에 기대지 않으니 어느 데스크톱에서나 똑같이 보인다. ([LIGHT-THEME-DESIGN.md](LIGHT-THEME-DESIGN.md))
3. **사람과 에이전트가 같이 쓴다.** 앱마다 `glasslet-cli` 하위 명령이 있어서 AI 에이전트도 사람이 쓰는 기능을 그대로 부른다. 새 기능을 넣을 때 CLI로도 할 수 있는지 같이 따진다. ([SUITE-PLAN.md](SUITE-PLAN.md))
4. **움직임으로 상태를 알린다.** 무엇을 눌렀는지, 무엇이 바뀌었는지, 지금 편집 중인지를 짧고 부드러운 애니메이션으로 보여 준다. 시스템에서 움직임 줄이기를 켜면 따른다. ([UX-GUIDELINES.md](UX-GUIDELINES.md) §9)
5. **익숙한 동작을 따른다.** Day는 구글 캘린더, Todo는 구글 태스크와 키보드·마우스 동작을 맞춘다. 새로 배울 게 없어야 한다. ([GCAL-PARITY.md](GCAL-PARITY.md))

## 설계 규칙

### 구조
공용 크레이트 위에 앱마다 실행 파일을 하나씩 둔다. 모든 앱이 함께 쓰는 Rust 코드는 `glasslet-shell`, Slint 부품은 `glasslet-ui`에 넣고, 계산이나 데이터 처리는 UI 없는 `*-core` 크레이트에서 시험한다. 배포는 `glasslet-suite` 패키지 하나로 묶는다. ([SUITE-PLAN.md](SUITE-PLAN.md), [PACKAGING-PLAN.md](PACKAGING-PLAN.md))

### 플랫폼
Linux는 Slint Qt 백엔드, Windows는 winit을 쓴다. 창을 다루는 코드는 앱에서 백엔드를 직접 부르지 않고 `glasslet_shell::native`를 거친다. ([QT-BACKEND.md](QT-BACKEND.md))
휴대폰은 앱 다섯 개를 따로 낸다. 화면을 새로 짜지 않고 데스크톱 앱을 그대로 Android로 빌드하며, 기준은 일반 사용자다. ([MOBILE-DESIGN.md](MOBILE-DESIGN.md), [MOBILE-BUILD.md](MOBILE-BUILD.md))

### 데이터와 동기화
메모와 설정은 Google Drive의 appDataFolder로, 일정과 할 일은 구글 캘린더·태스크 공식 API로 동기화한다. 창 위치처럼 기기마다 다른 값은 그 기기에만 둔다. 데이터를 잃지 않는 쪽을 늘 먼저 고르고, 비밀 값은 커밋하지 않는다. ([SUITE-SYNC-DESIGN.md](SUITE-SYNC-DESIGN.md), [GOOGLE-SIGN-IN.md](GOOGLE-SIGN-IN.md))

### 기본 UI
뒤로 가기, 오른쪽 클릭 메뉴, 팝업 닫기(제목 띠를 눌러도 닫힘), 여러 개 고르기, 키보드만으로 다 하기. 이런 건 누가 말하지 않아도 먼저 넣는다. 다 됐다고 말하기 전에 화면마다 직접 눌러 본다. ([UI-CHECKLIST.md](UI-CHECKLIST.md))
키는 되도록 한 글자로 정한다. 장애가 있는 사람이 쓰는 앱이고 데스크톱의 고정 키도 쓴다.

### 밝기
다크와 라이트는 앱마다 따로 고른다. 색은 `Look`에서만 가져오고 `#ffffff` 같은 값을 박아 넣지 않는다. 새 화면은 두 밝기에서 다 확인한다.

### 일하는 방식
- 시스템 기능이 앱에 안 닿으면 앱 안에 대체품을 만들지 않고 안 닿는 이유를 고친다. 고정 키가 그 예다.
- QCalc가 기준이다. QCalc에 버그가 있으면 여기서 고치고 ROADMAP.md에 적고 시험을 더한다.
- 설계 문서는 저장소 `docs/`에 둔다. 문서는 사람이 쓴 것처럼 읽혀야 한다.
- 큰 판단과 끝난 작업은 agy와 어드바이저로 한 번 더 본다.
- Windows 패키지는 기현님이 달라고 할 때만 만든다.
