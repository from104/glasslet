# 로드맵

[English](ROADMAP-en.md)

Glasslet은 QCalc(Quasar/Tauri, `github.com/from104/qcalc`)를 이어받는다.
모든 항목은 기준(oracle)인 QCalc의 동작과 테스트에 맞춰 확인한다.

## 0.1: 기본 계산기 (현재)
- [x] 엔진 이식: 입력, `+ − × ÷`, `%`, `x²`, `√x`, `1/x`, `±`, 기록
- [x] 64자리 소수, 오버플로 방지, 표시 반올림
- [x] 네 가지 색조의 유리 UI, 키보드 단축키
- [x] 결과 복사(Ctrl+C), 숫자 붙여넣기(Ctrl+V)
- [x] 색조와 창 크기 기억

## 0.2: QCalc 동등 기능
- [x] 엔진의 Shift 레이어: `n!`, `10ˣ`, `int`, `frac`, `sin`/`cos`/`tan`, `xʸ`, `ʸ√x`, `mod`, 상수 π π/2 e φ ln2 ln10, `×10` 식 빠른 키(엔진만, 단위·환율 모드용)
- [x] 엔진의 메모리: MS, MR, MC, M+, M−, M×, M÷
- [x] Shift 키 `'`(두 번 = 잠금), QCalc 글자 직접 입력(`q w e` = sin cos tan), `'` + 기본 키로 같은 자리의 키 입력(`'` Delete = MC), Ctrl 메모리 단축키 유지, 색조는 `p`와 머리말로 이동
- [x] 기록 패널(`y` 또는 머리말): 검색(Ctrl+F), 메모, 사용, 복사, 삭제 + 실행 취소(Ctrl+Z), 전체 삭제, 글자 크기(Ctrl+[ ])
- [x] 실행 간 저장: 설정 폴더의 `settings.json`(QCalc 내보내기 형식)과 `history.csv`(QCalc CSV)
- [x] 기록 CSV를 Downloads로 내보내기, QCalc/Glasslet CSV 또는 설정 JSON을 클립보드에서 가져오기(텍스트, 경로, 파일 관리자에서 복사한 file://). 파일 대화상자(`rfd`)는 아직 없음: 크기가 늘어 먼저 측정 필요
- [x] 숫자 형식 엔진: 묶음 표시 켜기/끄기, 3/4자리(Alt+,), 소수 자릿수(−1, 0, 2, 4, 6, 8, 16, half-even). 설정 화면은 0.8과 함께 추가
- [x] 모드: 탭, ←/→, Ctrl+1–5(지금은 Calc와 Radix). 모드별 키패드는 `glasslet-core::keys`의 배치 표에서 생성
- [x] Radix 모드: 입력/표시 진법 2/8/10/16(`<` `>`, `\\`로 교체), 워드 크기 ∞/4/8/16/32/64(`#`), `x<<y x>>y AND OR XOR NOT NAND NOR XNOR`, `x<<1 x>>1 x<<4 x>>4`, Shift 레이어의 A–F를 QCalc 글자에 배치(`z x c a s d`), 진법 표시 `₁₆` 또는 `0x`(Alt+\\, Ctrl+Alt+\\). 비트 연산 전에 숫자를 양의 정수로 바꾸고 알림 표시
- [x] 단위·환율 Shift 레이어(×2…÷1000, +5…−100)는 표에 있고 해당 모드 대기 중
- [x] 단위 모드: QCalc의 16개 범주와 175개 단위(생성 표), °C/°F/K/… 는 정확한 아핀 공식, 검색되는 선택기(`#` 범주, `<` 원본, `>` 대상, ↑/↓ Enter Esc), `\\`로 교체, Alt+\\로 단위 이름 숨김. QCalc 단위 설정 가져오기
- [x] 선택기의 즐겨찾기: 강조된 항목에서 ★ 클릭 또는 `*`, 맨 위에 표시. QCalc `favoriteCategories`, `favoriteUnits`, `favoriteCurrencies` 가져오기·내보내기
- [x] 환율 모드: QCalc의 340개 통화와 내장 환율 스냅샷. Frankfurter를 fawazahmed0(jsDelivr 대체) 위에 병합해 작업 스레드에서 수신. 환율 모드에서만, 저장된 환율(`rates.json`)이 12시간 넘었을 때만 수행. `#`은 즉시 갱신. 숫자 앞에 기호 표시(Alt+\\로 숨김). 시스템 TLS는 `ureq` + `native-tls`(+0.5 MB, rustls는 +1.3 MB)
- [x] 수식 모드: 64자리 소수 기반 자체 파서(mathjs 없음): `+ − * / ^`, `%`(숫자 사이는 나머지, 뒤에 오면 퍼센트), `!`, 암묵적 `×`(`2pi`, `2(3)`), `@` 현재 값, `$` 메모리, `deg`/`rad`, 상수 `pi e phi tau`, QCalc 도움말의 함수 26개(`?`로 목록 표시·삽입), 삼각·역삼각 함수는 도 단위. QCalc의 7행 수식 키패드와 줄바꿈 키. Space로 편집기 열기, ↑/↓로 수식 불러오기, Esc로 나가기. 수식 기록은 텍스트 유지(CSV `expression` 열, QCalc JSON `mode`/`expression`)
- mathjs에서 이식하지 않는 것: 행렬, 수식 안 단위, 복소수, 사용자 변수
- [x] 색조: Suite 공용 여섯 가지, Memo와 공유(autumn, forest, azalea, amethyst, ocean, grey. 2026-12-01, 기존 13개). QCalc `themes.currentTheme`는 가장 가까운 여섯 가지로 매핑해 가져옴(`glasslet_shell::tint::canonical`). 저장된 옛 인덱스도 변환
- [x] 설정(`o` 또는 머리말): 색조, 모드별 숫자 형식(QCalc `numberFormatPerCalculator`), 묶음 표시, 묶음 자릿수, 소수 자릿수, 기록 글자 크기, 키 위 글자 표시(QCalc `showButtonAddedLabel`), 항상 위(Wayland 제외, QCalc와 같음), 0에서 시작(QCalc `initPanel`, 꺼두면 마지막 숫자 복원), 설정 + 기록 JSON 내보내기, 클립보드에서 가져오기, 초기화(두 번 선택)
- [x] 기록: 한 줄 전체 복사(`=` 버튼: 식 = 결과, 메모)
- [x] 설정 → 키보드 단축키(현재 모드, 표에서 생성)와 정보
- [ ] 테마 편집기(자체 색조)와 QCalc `userThemes`: 일부 구현(Suite 여섯 가지 색조, 밝게·어둡게, QCalc 테마는 가장 가까운 색조로 매핑). 자체 색조는 나중에(기현님, 2026-12-10)
- [x] 어두운/밝은 모드: 어두운 모양 옆에 밝은 모양 추가, 데스크톱을 따르거나 설정에서 선택(docs/LIGHT-THEME-DESIGN.md, 2026-12)
- [x] 한국어와 영어(기현님: 이 둘 먼저): 모든 인터페이스 문자열, 스크린 리더용 키 이름, 오류, 도움말, QCalc의 단위·범주·통화 이름. 설정 → 언어: 시스템 / 한국어 / English. QCalc `useSystemLocale`/`locale` 가져오기
- [ ] 나머지 여덟 언어(ja zh hi de es fr pt ru): 단위·통화 이름은 이미 있음. 인터페이스 문자열은 영어로 대체. 나중에(기현님, 2026-12-10)

## 0.3: Glasslet Suite (2026-12-02)
- [x] Glasslet이 Glasslet Calc로 변경. 공용 크레이트 `glasslet-shell`, `glasslet-ui`. 파일은 `calc/`에 저장
- [x] Glasslet Memo 첫 버전(아래 "Glasslet Memo" 참조)
- [x] Glasslet Clock 첫 버전: 알람(음력, 공휴일), 타이머, 스톱워치, Memo 알림, `glasslet-cli clock`
- [x] 앱별 밝은 모양, 공용 여섯 가지 색조, 모션 토큰과 동작 줄이기
- [x] GitHub 릴리스에 형식별 Suite 패키지 하나씩(deb, rpm, Flatpak, MSI. Snap은 0.4.0 이후 제외). AppImage와 setup.exe 제외. Clock의 매일 업데이트 확인(docs/PACKAGING-PLAN.md)
- [x] 모든 패키지 빌드·설치: 0.2 위에 MSI(Windows VM에서 빌드·시험 완료). 0.4.1에서 deb(Ubuntu 26.04)·rpm(Fedora 44) 컨테이너, Flatpak(KDE 6.10 런타임), Windows 11 VM의 MSI를 설치해 실기 시험(docs/TEST-REPORT-2026-12-13.md)
- [ ] 실제 데스크톱에서 확인: X11의 Clock, GNOME 밝게/어둡게와 동작 줄이기 실시간 변경, Windows의 Memo와 Clock

## 0.4: Day, Todo, Google, Android (2026-12-08)
- [x] Glasslet Day 첫 버전: Google Calendar의 보기, 키, 마우스, 사이드바. Google Calendar 또는 CalDAV 동기화(docs/DAY-DESIGN.md)
- [x] Glasslet Todo 첫 버전: Google Tasks의 모양, 키, 마우스, 목록을 한 보드의 열로 배치. Google Tasks 미러와 Drive 동기화(docs/TODO-DESIGN.md)
- [x] 내장 클라이언트로 Suite의 Google 동기화, 모든 앱 설정에 Google 블록 하나, 여러 계정(docs/GOOGLE-ACCOUNTS-DESIGN.md)
- [x] 데스크톱 코드로 Android에서 Calc, Memo, Clock, Day, Todo 동작(docs/MOBILE-BUILD.md)
- [x] 태블릿·폴더블 배치: 창 폭에 따른 두 칸, 반쯤 접은 자세(docs/ADAPTIVE-DESIGN.md 1~5단계)
- [ ] 넓은 화면의 Memo 보드(docs/ADAPTIVE-DESIGN.md 6단계)
- [ ] 실제 폴더블·태블릿에서 확인: 접기, 반쯤 접은 자세, 접는 동안의 한글 조합, TalkBack 순서
- [x] 모든 Suite 창의 창 스냅. Memo의 보드 메모는 한 보드 창 안의 프레임
- [ ] 실제 Google 계정으로 확인: 로그인, 모든 종류의 동기화, 여러 계정
- [ ] 실제 시스템에서 확인: 보드 메모 프레임 사이의 한글 입력, Windows의 보드 메모, 태블릿 터치
- [x] Memo의 공유 받기(docs/MEMO-SHARE-PLAN.md, 2026-12-10): Android 공유 시트와 텍스트 선택 메뉴("메모로"), `glasslet-memo --new [-|TEXT] [--title T]`와 `--import FILE…`, 파일 관리자의 "열기 프로그램"(.desktop MimeType), Windows "열기 프로그램". 메모 보내기는 Android 공유 시트로
- [ ] 실제 시스템에서 공유 받기 확인: 문서 포털을 통한 Flatpak "열기 프로그램", Windows 열기 프로그램(MSI), 휴대폰의 Android(Chrome 링크, 파일)

## 0.4.1: 접근성, 일관성, 팁 (2026-12-14)
- [x] 접근성, 앱 사이 일관성, 짧은 팁(docs/PLAN-0.4.1.md)
- [x] Memo 잠금 1·2단계(아래 "Memo와 보드 잠금"), Memo 설정의 데이터 폴더 바꾸기
- [x] Clock 숫자·넘김 시계판, Android 홈 화면 위젯
- [x] `glasslet-cli memo`, 에이전트 스킬 `skills/glasslet/`
- [x] Todo 공유 받기, Android Memo 여러 파일 받기와 .md 파일로 보내기
- [x] 설치한 패키지로 하는 실기 시험 절차와 도구(docs/E2E-TEST.md, `tools/e2e/`)
- [x] Snap 제외: 0.4.0 Snap은 실행되지 않았고 strict Snap은 UNIM 입력기에 닿을 수 없음
- [x] 릴리스 빌드(CI) 패키지 전부를 설치해 시험, 그 패키지에서 구글 로그인 확인(DEVELOP.md "릴리스")

## 0.4.2: 메모별 암호, CLI 정리, 보안 (2026-12-16)
- [x] Memo 메모별 암호와 암호 보드(잠금 형식 GLK2, docs/MEMO-LOCK-KEYS.md), 새 잠금 카드, *즉시 가리기*
- [x] `glasslet-cli` 정리: 목록 `--json`을 `{"v": 1, "items": [...]}`로 통일(호환 깨짐), `--help`는 실행하지 않음, `sync pause|resume`, `memo import --jsonl`, `--created`
- [x] Day·Todo 제목 띠 단추의 창 관리자 최대화 전환
- [x] 메모리 누수·보안 점검: 닫은 메모 창 해제, 복구 공개키 기기 고정, Argon2 비용 상한, 새 데이터 파일 0600, `write_atomic` 경쟁
- [ ] 릴리스 빌드(CI) 패키지 전부를 설치해 시험, 그 패키지에서 구글 로그인 확인(DEVELOP.md "릴리스")

## 0.4.3: 0.4.2 이후 수정 (2026-12-17)
- [x] Day 클라우드 동기화: 여러 캘린더에 든 같은 iCalUID 일정을 (캘린더, UID)로 구분, 동기화 상태 v2, CLI 키 `<캘린더 id>/<UID>`
- [x] Day 설정: 계정 줄 오류의 폭 넘침, 동기화 오류를 종류별 짧은 문장으로
- [x] Android: Memo·Clock `INTERNET` 권한, Calc·Memo·Clock 백업 제외 규칙
- [x] Android 빌드 경고 0: AGP 9.2.0, Gradle 9.4.1, `DisplayListener`
- [x] Android 구글 로그인: 앱 복귀까지 토큰 요청 재전송(다섯 앱), 오류를 종류별 짧은 문장으로
- [x] Android Memo 메모 동기화: 데스크톱과 같은 Drive 동기화
- [x] Android Calc: 표시창 보조 글자 바닥선·결과 줄 위치, 선택 칸 높이, 위 띠 설정 버튼 상시 표시
- [ ] 실제 휴대폰에서 구글 로그인, Memo·Clock 동기화 확인
- [x] 실제 구글 계정에서 여러 캘린더에 든 같은 일정 동기화 확인
- [x] 릴리스 절차 1~6단계: 버전, 문서, CI 시험 빌드, 설치 시험(DEVELOP.md "릴리스")
- [x] 릴리스 절차 7단계: 실제 계정 로그인
- [x] 0d022e9 뒤 Android 수정이 든 패키지 설치 시험(태그 빌드 f32333a): deb Ubuntu 39/39, MSI Windows VM, APK 다섯 개 에뮬레이터 21/21
- [x] 릴리스 절차 8~9단계: 태그와 게시(2026-12-17), 한 줄 설치(깨끗한 Ubuntu 컨테이너), 스킬 핀 v0.4.3

## 0.4.4: 0.4.3 이후 수정 (2026-12-18)
- [x] Day: 구글 캘린더 일정 수정 동기화 400 "Required"(없는 확장 속성 키에 null)
- [x] 릴리스 절차 1~6단계: 버전, 문서, CI 시험 빌드(20b8815), 설치 시험
- [x] 릴리스 절차 7단계: 같은 코드의 deb(0.4.3 문자열)로 gofu 실제 계정 동기화 오류 없음. 0.4.4 deb의 실제 동기화는 미확인
- [x] 릴리스 절차 8~9단계: 태그와 게시(2026-12-18), 한 줄 설치(깨끗한 Ubuntu 컨테이너). 스킬은 바뀌지 않아 핀 v0.4.3 유지

## 0.4.5: 단축키 통일 (2026-12-20)
- [x] 다섯 앱 단축키 통일(docs/SHORTCUTS.md): F5 지금 동기화, F6 팁, Ctrl+, 설정, Ctrl+F 검색, Ctrl+N 새로 만들기, `?` 도움말. Calc F2·`q` 제거
- [x] agy 교차 검증에서 나온 단축키 버그 수정(열린 창·메뉴 뒤에서 단축키 실행, Clock Ctrl+N 반복, Memo 읽기 전용 F5)
- [x] 릴리스 절차 1~6단계: 버전, 문서, CI 시험 빌드(505cbae), 설치 시험(deb·rpm·Flatpak·MSI·APK)
- [x] 릴리스 절차 7단계: gofu 0.4.5 deb에서 기현님 실제 계정 Day·Todo·Memo F5 동기화 오류 없음
- [x] Day 검색 줄의 접근성 이름이 「빠른 추가」로 읽힘 (0.4.5 뒤 수정)
- [x] Clock: 창이 포커스를 잃었다 돌아오면 열린 팁 창이 Esc를 못 받음(0.4.4부터, 0.4.5 뒤 수정. 다른 네 앱은 이미 정상)
- [x] 릴리스 절차 8~9단계: 태그와 게시(2026-12-20), 한 줄 설치(깨끗한 Ubuntu 컨테이너 0.4.5), 사이트 0.4.5 문구와 키 안내. 스킬은 바뀌지 않아 핀 v0.4.3 유지

## 0.4.6: 0.4.5 이후 수정 (2026-12-23)
- [x] 창·메뉴·시트를 연 직후 키 포커스가 사라지던 문제(다섯 앱)
- [x] Todo: Tab·Shift+Tab으로 하위 할 일 만들기·되돌리기. 한글 조합 중에도 동작(컨테이너, fcitx5 한글)
- [x] Day: 구글 캘린더 사이 이동을 `events.move`로. 그 사이 구글에서 바뀐 내용도 받음. 창 밖에서 추가한 계정 감지
- [x] 저장을 화면과 다른 스레드에서(다섯 앱). 디스크가 바쁠 때 멈추던 문제
- [x] Calc: 낮은 화면의 첫 창 높이
- [x] Memo: CLI·동기화가 바꾼 메모, 늦게 뜬 새 메모, 다른 창에 다녀온 빈 메모에서 친 글이 사라지던 문제
- [x] Memo: 글이 있는 메모의 창을 떠났다 돌아오면 치던 자리에서 이어짐(전에는 줄을 누르기 전까지 글자와 Ctrl+N이 듣지 않음)
- [ ] Memo: 트레이를 만들지 못한 세션에서 마지막 창을 닫아도 앱이 끝나지 않음(글은 저장됨)
- [x] 테스트 코드 절반으로(735개 → 382개)
- [x] 코드 정리(docs/MODERNIZE-PLAN.md): clippy pedantic, 모듈 분할, `cargo deny`
- [x] 릴리스 절차 1~6단계: 버전, 문서, CI 시험 빌드(aac971c), 설치 시험(deb·rpm·Flatpak·MSI·APK)
- [ ] 릴리스 절차 7단계: 실제 계정 동기화, 캘린더 사이 일정 이동
- [x] 릴리스 절차 8~9단계: 2026-12-23 태그 v0.4.6(91aa0c7f)과 게시(자산 9개와 SHA256SUMS 확인), 한 줄 설치(Ubuntu 24.04 컨테이너, 0.4.6), 사이트

## 0.4.8: 유리 타일 시계, Windows 런타임 (2026-12-29)
- [x] Clock 유리 타일 화면, 세계 시계, Android 위젯 "알람과 타이머"(docs/CLOCK-DESIGN.md)
- [x] Windows: C 런타임을 실행 파일에 포함(`.cargo/config.toml`), MSI 빌드에서 `vcruntime140` 의존 검사
- [x] Windows: 첫 창이 작업 표시줄에 가리던 문제, 최대화한 채 닫은 창의 복원 자리(Calc·Memo·Clock). 첫 창이 늦게 뜨는 경우는 재현하지 못해 원인은 추정이며, 수정 뒤 60번 모두 정상
- [x] 릴리스 테스트 슈트 `tools/e2e/suite.sh`(docs/REAL-DEVICE-TEST.md), 최종 코드의 패키지로 열 가지 모두 통과
- [x] Windows의 최대화와 트레이(가상 머신), 화면 배율과 모니터 여러 대(실제 PC)
- [ ] 실제 휴대폰·태블릿 확인
- [ ] Clock(Android): 알림 권한을 거부하면 잠긴 휴대폰에서 울릴 때 화면이 저절로 켜지지 않을 수 있음. 전원 단추를 누르면 끄기 단추가 나온다. 화면을 켜는 방법 세 가지가 안정적으로 동작하지 않아 보류
- [ ] Android 위젯 타이머: 휴대폰 시험에서 타이머가 시작되지 않은 것으로 보이는 실패 1회. 원인 미확인, 이후 유효한 반복 7회와 전체 재실행에서 재현 안 됨
- [ ] `deny.toml`의 RUSTSEC-2026-0724 예외 제거(공지가 zbus 5.19.1을 수정판으로 표시하면)
- [x] 릴리스 절차 1~6단계: 버전, 문서, CI 시험 빌드, 설치 시험(deb·rpm·Flatpak·MSI·APK)
- [x] 릴리스 절차 7단계: 실제 계정 동기화(Windows PC, MSI)
- [x] 릴리스 절차 8~9단계: 태그와 게시, 한 줄 설치, 사이트

## 0.4.7: 태블릿과 폴더블, 플립 시계 (2026-12-25)
- [x] Android 넓은 화면 배치(docs/ADAPTIVE-DESIGN.md 1~5단계): Clock·Memo 두 칸, 반쯤 접은 Clock·Calc, 데스크톱을 따른 Calc·Day
- [x] 폴더블을 접거나 펼 때 Calc·Memo·Clock이 다시 시작하던 문제
- [x] Clock: 플립 시계, Android 디지털·아날로그 위젯, 잠금 화면 위 알람과 「끄기」
- [x] CI 시간 단축: push 8.5분 → 2.7분, 시험 빌드 30분 → 11.5분. 태그는 같은 커밋의 시험 패키지를 게시
- [ ] 넓은 화면의 Memo 보드(docs/ADAPTIVE-DESIGN.md 6단계)
- [ ] 실제 태블릿·폴더블·휴대폰 확인, 잠긴 휴대폰의 알람
- [x] 릴리스 절차 1~6단계: 버전, 문서, CI 시험 빌드, 설치 시험(deb·rpm·Flatpak·MSI·APK)
- [ ] 릴리스 절차 7단계: 실제 계정 동기화
- [x] 릴리스 절차 8~9단계: 태그와 게시, 한 줄 설치, 사이트
- [ ] Todo: 첫 실행 팁을 닫은 직후 검색을 열면 Esc와 F6이 한 번 듣지 않는 경우(e2e `tipsesc`에서만 가끔 발생, 0.4.6에도 있음, 원인 미확인)

## 공유, 첫 단계 이후 (docs/MEMO-SHARE-PLAN.md)
- [ ] Wayland의 GNOME: 선택한 텍스트를 Memo로 보내기(그곳에서는 다른 앱의 선택을 읽을 수 없음. Memo를 띄우고 클립보드를 읽는 키로 대체, 사용자가 먼저 복사)
- [x] Android: 여러 파일 한꺼번에(`SEND_MULTIPLE`, 처음 10개, 2026-12-13)
- [ ] Windows "보내기": 사용자별 바로가기. 컴퓨터 단위 MSI는 올바른 사용자에게 둘 수 없음(ICE91, 관리자 권한 또는 SYSTEM 설치는 그 계정에 둠)
- [ ] Dolphin 서비스 메뉴("메모 만들기")
- [x] Todo도 같은 방식으로 공유 받기("할 일로", 2026-12-13): Android 공유 시트·텍스트 선택 메뉴, `glasslet-todo --add`
- [ ] Windows: 시스템 공유 시트로 메모 보내기(`IDataTransferManagerInterop`)
- [ ] Linux: 메일로 메모 보내기(포털 OpenURI, `mailto:`)
- [x] Android: 메모를 .md 파일로 보내기(AndroidX 없는 자체 `ShareFiles` 제공자, 2026-12-13)
- [ ] 그림과 PDF(먼저 Memo와 Drive 동기화에 첨부 저장소 필요)
- [ ] Windows 공유 대상(MSIX 패키지 필요)
- [ ] 다른 인코딩(EUC-KR)의 텍스트: 현재 거부, 추측하지 않음

## Clock 위젯과 디지털 시계판 (기현님, 2026-12-10)
- [x] Clock의 Android 홈 화면 위젯(시간, 날짜, 다음 알람, 탭하면 Clock 열기)
- [ ] Clock의 Windows 위젯(위젯 보드, 보드가 담지 못하면 작은 항상 위 바탕화면 시계)
- [x] 주 창의 디지털 시계판: 세그먼트 숫자, 넘김 카드. 설정·시계판 메뉴·F 키·`glasslet-cli clock face`로 선택
- [x] 위젯용 디지털 시계판(Android 위젯은 숫자 시계)
- [x] 플립 시계 개편(2026-12-25): 디지털 시계판을 플립 시계 하나로, 아날로그 판 뒤 둥근 사각형 제거, Android 디지털(플립)·아날로그 위젯, 잠긴 화면 알람 보완
- [x] 전면 재디자인(2026-12-28): 모든 화면을 유리 타일로, 탭 대신 첫 화면의 네 타일, 세계 시계 화면, Android 위젯 "알람과 타이머"(`docs/CLOCK-DESIGN.md` §3)

## Memo와 보드 잠금 (기현님, 2026-12-10)
- [x] 메모 잠금 1단계: 앱 공통 암호와 복구 키, 잠긴 메모는 목록 미리보기와 검색에서 숨김, 자동 잠김, `glasslet-cli memo lock|unlock` (`docs/MEMO-LOCK-DESIGN.md`)
- [x] 잠금과 md 파일·Drive 동기화: 같은 `.md` 안의 암호문(암호화 파일). 공유는 잠금을 연 뒤에만
- [x] 잠금 2단계: 보드 전체 잠금, 암호 바꾸기, 제목 숨기기, 휴대폰 시스템 잠금 해제(지문·PIN), 화면 잠금 때 잠김 (`docs/MEMO-LOCK-DESIGN.md` §9)

## 0.4.0 이후 과제 (기현님, 2026-12-11)
- [x] 앱 사이 UI·UX 일관성 통일. 특히 Android(0.4.1, `docs/PLAN-0.4.1.md` §2.1, `docs/UX-GUIDELINES.md` §11)
- [x] Calc 외 앱(Memo, Clock, Day, Todo)에 짧은 팁(0.4.1, 공용 `TipsDialog`, `docs/PLAN-0.4.1.md` §3.1)
- [x] 접근성 기능 검증과 보완(0.4.1, `docs/PLAN-0.4.1.md` §1.5). 실청취는 아래 "접근성" 절
- [ ] 패키지 저장소 등록: Flathub, Play 스토어 등(winget은 2027-01-01 등록)
- [ ] 저장소 심사·사용자에게 AI 저품질 생성물(AI slop)로 오인되지 않을 방안 검토. 제안: 스토어 설명과 스크린샷은 실제 화면, 문서와 문구는 건조하게, 만든 사람과 용도(장애인 접근성)를 밝힘
- [ ] 구글 OAuth 앱 검증: 쓰는 범위(`calendar`, `calendar.events`, `calendar.calendarlist.readonly`, `tasks`, `drive.appdata`)의 민감·제한 분류를 확인하고 민감 범위 검증 신청
- [ ] 다음 새 앱 후보: Glasslet Scribe(받아쓰기·전사). 설계는 docs/SCRIBE-DESIGN.md
- Glasslet Clip(클립보드 관리기): 만들지 않음(기현님, 2026-12-17). 시스템을 너무 많이 건드리고 더 나은 앱이 이미 많다. 조사는 docs/CLIP-RESEARCH.md에 남김

## QCalc 동작 점검 (기현님, 2026-11-27: "모양 말고 기능만")
- [x] QCalc의 Notify처럼 위쪽에 토스트: 완료/오류 2초, 실행 취소가 있는 경고 8초, `$q.notify` 계열 5초
- [x] 결과 필드: 고정 높이. 결과가 보이는 동안 레이블에 마지막 계산, 두 번째 숫자 입력 중에는 왼쪽 숫자 표시. 대기 연산자 아이콘, 메모리 칩(메모리를 3초간 표시), MS/MR/MC 토스트
- [x] 결과 필드 메뉴(클릭 또는 오른쪽 클릭): 표시된 결과 복사, 결과 숫자 복사, 붙여넣기(보조 필드는 변환해 되돌려 붙여넣음). Ctrl+C/V 주, Ctrl+Shift+C/V 보조, Ctrl+Insert
- [x] 키: 길게 누르기(600 ms)로 다른 레이어 실행. 실행된 Shift 기능을 키 위에 1초 표시. 마우스를 0.5초 올리면 단축키 표시. 꺼진 키는 "Disabled button"으로 읽음
- [x] 기록: 기록별 현지 시각. 기록 메뉴(메모/표시값/숫자/시각/식 복사, 수식/주/보조로 불러오기, 삭제). 메모 제자리 편집. 삭제 → 기록별 실행 취소 토스트. 메모, 계산, 시각 검색과 일치 표시. 맨 위로 스크롤. ↑ ↓ PgUp PgDn Home End. 글자 크기 FAB
- [x] 예/아니오 대화상자: 기록 삭제, 기록 가져오기, 설정 초기화, 설정 가져오기
- [x] F1 도움말, F2 정보, F3 설정, F4 기록, F5 팁. Escape는 페이지를 닫음(더는 지우지 않음). Alt+T 토스트. ≡ 메뉴에 팁과 단축키 표시
- [x] 짧은 팁 대화상자(QCalc의 팁 15개 한/영, 시작 체크박스 `glasslet.showTips`)
- [x] 스크린 리더: 계산이 끝나면 정중한(polite) 라이브 영역 "Result: …" 알림. 토스트도 라이브 영역

## 레이아웃 (기현님, 2026-11-26): QCalc의 배치, Glasslet의 모양
- [x] 좁은 창: ≡ 메뉴, 모드 탭, 기록·설정 버튼. 페이지(기록, 설정, 도움말, 정보)가 계산기를 대체하고 ←로 복귀
- [x] 넓은 창(QCalc처럼 660px 이상): 계산기와 페이지를 나란히, 기본은 기록. 페이지 머리말에 ? ⓘ ⚙ ✕
- [x] 식을 위에 둔 컴팩트 결과 필드와 숫자용 QCalc의 Digital-7 Mono(단위, 기호, 진법 표시는 일반 글꼴). 변환 선택과 아래쪽 두 번째 결과 필드
- [x] 키 위에 Shift 레이블을 작게 표시(QCalc `showButtonAddedLabel`, `;`), Shift 중에는 점등
- [x] QCalc 단축키: `,` 묶음 표시 켜기/끄기, `[` `]` 소수 자릿수, `;` 추가 레이블, `q` 종료, Alt+T/I/N. `,`는 더 이상 소수점이 아니고 `q w e`는 QCalc처럼 Shift 필요
- [x] Glasslet용 도움말과 정보 페이지를 한국어·영어로 작성
- [x] QCalc에 더 가깝게(400px, 860px에서 QCalc 0.13.7 스크린샷과 비교): QCalc의 Material 아이콘을 쓴 머리말 띠(탭, 기록, 설정, ? ⓘ, 🔍 ⤓ ⤒ 🗑), 컴팩트 결과 필드, 캡션과 교체 아이콘이 있는 선택 상자, 토글·선택·단계 슬라이더와 QCalc 순서의 초기화/내보내기/가져오기 묶음이 있는 설정 페이지, 기록 빈 화면과 글자 크기 버튼, 펼침 구역 셋과 계산기 버튼이 있는 도움말, 개발자/라이선스/GitHub 행이 있는 정보
- [x] Digital-7 Mono(Style-7, "개인용 무료")를 Glasslet LCD로 교체. DSEG7 Classic Italic(SIL OFL 1.1)에서 같은 메트릭으로 제작(`tools/fonts/make-lcd.py`, 2026-12-10)

- [x] QCalc식 전환(설정 → 화면 전환, 기본 켜짐): 모드는 방향대로 180ms 슬라이드, 기록은 페이드, 다른 페이지는 오른쪽에서 220ms 슬라이드, 좁은 창에서 뒤로 가면 계산기가 왼쪽에서 진입, 좁음 ↔ 넓음 전환은 분할을 부드럽게 이동
- [x] 목록(단위, 통화, 색조, 함수)은 키패드 위에만 표시해 결과가 계속 보임. 넓은 창은 너비 절반, 가운데 정렬
- [x] ≡는 드롭다운 메뉴(모드, 기록, 설정, 도움말, 정보. ↑ ↓ Enter Esc)
- [x] 선택 상자는 목록을 열 때 목록 아이콘, 순환할 때 반복 아이콘 표시(진법, 워드 크기, 투명도, 언어)
- [x] 모드 전환은 양쪽 면이 함께 스와이프: 새 면이 들어오면서 옛 면이 나감. 전환을 끄면 깜빡임 없음

## 창 뒤 흐림
- 리퀴드 글라스(앱 자체 배경을 굴절하는 OpenGL 언더레이)를 만들었다가 다시 제거(기현님, 2026-11-26): GNOME에서 창 뒤 데스크톱을 휘거나 흐릴 수 없었음. 메모: docs/slint-research.md §3
- [x] KDE Plasma: KWin에 창 뒤 흐림 요청(`_KDE_NET_WM_BLUR_BEHIND_REGION`). KDE에서는 미시험
- [-] ~~GNOME(GNOME 50부터 Wayland 전용)~~ 중단: 앱은 뒤에 있는 것을 읽거나 흐릴 수 없고 Glasslet은 유리를 직접 그림(컴포지터 흐림 없음)
- [-] ~~Windows 창 뒤 흐림(DWM Acrylic)~~ 중단: Glasslet은 유리를 직접 그리며 컴포지터 흐림에 의존하지 않음(CLAUDE.md). 조사만 하고 구현 안 함

## 창 (기현님, 2026-11-26)
- [x] Wayland 세션에서 Glasslet은 XWayland로 실행(항상 위에 필요, 그 외 차이 없음). `GLASSLET_WAYLAND=1`이면 네이티브 Wayland 유지. X11 배율은 GNOME의 글자 배율 제외
- [x] 프레임 없음, 둥근 모서리(22px), 진짜 반투명 유리(창 알파, 흐림 없음). 자체 제목 표시줄: 끌기, 투명도 슬라이더(30–100%), 견본이 있는 색조 드롭다운, ◇ 항상 위, 최소화, 닫기. 가장자리와 모서리로 크기 조절
- [x] FemtoVG 렌더러, 소프트웨어 대체(`SLINT_BACKEND`로 재정의)

## 접근성 (1.0 이전)
- [x] 스크린 리더가 결과마다 낭독: Slint 1.19의 `accessible-live-region`을 결과와 토스트에 사용. Orca로는 아직 못 들음: 여기서는 AT-SPI가 `IsEnabled` false를 보고(스크린 리더 미실행)해 AccessKit이 버스에 오르지 않음. Orca를 켜고 확인 필요
- [ ] 모든 키와 화면을 Orca와 NVDA로 검증
- [x] 이름·역할, Menu 키 메뉴, 목록 커서를 따라가는 낭독 초점, 데스크톱 고대비 따르기, Android 휴대폰 글자 크기(0.4.1)
- [x] 흰 바탕화면 위 보조·강조 글자 4.5:1: 기본 불투명도 0.9(기현님), 잉크가 유리 투명도를 따라 진해짐(0.4.1)
- [ ] 어두운 유리의 빛 반점 중심 위 보조 글자는 불투명이어도 4.5:1 미만(`contrast.py --spots`)
- [ ] TalkBack 실기기 청취, Android 200% 글자 잘림 전수
- [x] 동작 줄이기 준수: 데스크톱 설정(포털, 없으면 GNOME)에 따라 이동과 슬라이드는 멈추고 페이드는 유지(0.3.0). 실제 GNOME 데스크톱의 실시간 변경은 아직 미확인

## 배포
- [x] Windows 설치 프로그램(MSI), deb, Flatpak(`io.github.from104.glasslet`)
- [x] rpm(`glasslet-suite`, 0.4.1에서 Fedora 44 컨테이너에 설치해 시험)
- [x] Snap 제외(0.4.1)
- [x] winget(`from104.GlassletSuite`, 0.4.8부터, 2027-01-01 등록)
- [x] Slint가 지원하는 Android(0.4: 다섯 앱 모두)
- [x] Slint 라이선스 선택: 로열티 무료(기현님, 2026-12-10). 모든 앱에 "Made with Slint"(0.4.1부터 다섯 앱 ≡ 메뉴의 같은 정보 페이지)와 README의 배지

## QCalc에서 이어받은 후속 과제
- QCalc 0.13.7은 `5 × %`에서 무관한 기록을 삭제. Glasslet은 이미 수정: `percent()`는 방금 만든 기록만 교체
- QCalc는 음수의 홀수 제곱근(`-8 ⁿ√ 3`)에서 NaN 반환. Glasslet은 −2 반환
- QCalc의 `tan 90°`는 큰 수를 표시. Glasslet은 "Result is undefined" 표시
- π, MR, MS 뒤에 QCalc는 표시된 숫자에 다음 숫자를 이어 붙임. Glasslet은 다른 결과 뒤처럼 새 숫자 시작

전체 기능 목록과 단계 계획: `docs/PORT-PLAN.md`.
- QCalc의 기록 실행 취소는 기록을 옛 인덱스에 되돌려, 삭제 둘을 순서 바꿔 취소하면 엉뚱한 자리에 놓임. Glasslet은 삭제된 기록을 각각 보관하고 id 순서로 복원
- QCalc의 진법 접두사는 하나씩 밀려 있었음(10진수가 `0x`, 16진수는 없음). Glasslet은 `0b` `0o` `0x` 사용

## Glasslet Memo (memo-v0.1, 2026-11-29)
설계: MEMO-DESIGN.md(프로젝트 파일). 크레이트 `glasslet-memo-core`(로직, 테스트됨)와 `glasslet-memo`(창).

완료: 메모 창(포커스/호버 시 띠, + … ×, Calc와 공유하는 여섯 색조(slate는 grey에 병합), 항상 위, 숨기기, Undo가 있는 휴지통 삭제), 입력 중 md 원문과 평소 렌더링 표시(Ctrl+E), 클릭되는 체크박스, 목록 이어쓰기, 선택 막대(굵게, 코드, 링크, 체크박스), 500 ms 뒤 자동 저장, 제목에 맞춘 파일 이름 변경, 목록(보드별 묶음, 초성·오타 대응 즉시 검색, 설정, 휴지통, 도움말), 코르크 보드(끌기, 크기, 이동, 확대/축소, 검색 강조와 이동), 2초마다 외부 변경 확인(입력 덮어쓰기 전 확인), 단일 인스턴스(두 번째 실행은 목록 표시), 자동 시작(Linux .desktop, Windows Run 키), 한 표에서 생성하는 ko/en.

동기화(2026-12-03, docs/MEMO-SYNC-DESIGN.md): Google Drive 앱 데이터 폴더(메모당 파일 하나, 삭제는 묘비, 충돌 사본, 안전 정지, 저장과 공유하는 쓰기 잠금), "동기화 폴더로 이동…", `glasslet-cli memo sync`. 공용 Google OAuth는 `glasslet-google`로 이동(Day도 사용). 실제 Google 계정으로는 아직 미확인(OAuth 클라이언트 파일과 Drive API 활성화 필요). 그 과정에서 수정: `Store::save_board`가 다른 프로그램의 board.json 변경을 되돌릴 수 있었음(이제 먼저 다시 읽음). `write_atomic`이 이름 변경 전에 디스크로 동기화.

남은 것:
- [x] `glasslet-cli memo …`: new, import, ls, search, show, edit, mv, tint, open, rm, restore, trash, board(2026-12-13)
- 창 위치는 X11(XWayland, Calc와 같음)로 저장·복원. 헤드리스 sway는 클라이언트 이동을 무시해 복원과 "새 메모를 오른쪽에"는 실제 데스크톱(GNOME, KDE, Windows)에서 미확인
- 흐린 md 기호(원문 보기), Alt+↑/↓ 줄 이동(자체 텍스트 위젯 필요). 줄을 선택하는 여백은 완료(0.3.0)
- ~~메모를 보드에서 바탕화면으로 끌기~~: 0.3.0에서 완료(보드는 작은 바탕화면, 보드 앵커로 또는 앵커에서 끌기)
- [x] 설정 페이지에서 데이터 폴더 변경(2026-12-13): "데이터 폴더 바꾸기…"는 시스템 폴더 선택 창(Linux XDG 포털, 없으면 kdialog·zenity, Windows 셸 대화상자)으로 고르고 복사·확인 뒤 다시 시작, "기본 폴더로 되돌리기…". 패키지는 남음. 밝은 모양과 Memo 아이콘은 완료(0.3.0)
- 설계의 2단계: 잠금, 태그와 필터 문법, 보드 전환기 썸네일, 카드 더미

MEMO-REVIEW.md(Antigravity, 2026-11-29): 데이터 손실 지적 수정(외부 이름 변경/삭제, 저장 실패, 다른 곳의 board.json, 입력마다가 아닌 떠날 때 이름 변경), 데이터 폴더 안으로 경로 제한, Windows 이름, 공용 원자적 쓰기, md(앵커, 숫자 태그, 펜스, HTML, 취소선), 보기(자동 모드의 Ctrl+클릭 링크, 렌더 설정, 카드의 보기), 보드(휠은 멈출 때 한 번 저장, 검색 너비, 크기 조절, 다른 보드 칩), 키(CapsLock, F1, Ctrl+T), 접힌 제목, 2초마다 건드리는 잠금 파일 대신 OS 잠금, 글자 기준 한글 오타, 자동 시작(Flatpak 호스트 경로, AppImage, Windows에서 콘솔 없음, 꺼낸 메모가 없으면 로그인 시 아무것도 표시 안 함). 2차(2026-11-29): 폴더 순회는 스레드에서 실행(앱 자체 변경 전에 시작한 순회는 버림), 창은 모니터를 이름으로 기억하고 그 안의 논리 위치를 사용, 모든 화면 밖의 위치는 가장 가까운 화면 안으로 이동(X11에서 확인), 모든 창의 Windows 실시간 크기 조절, 트레이 아이콘(목록, 새 메모, 모두 표시/숨기기, 종료. GNOME은 AppIndicator 확장 필요), `$SNAP_USER_DATA`를 통한 Snap 자동 시작(snapcraft.yaml에 `autostart: glasslet-memo.desktop` 명시 필요). 아직 남은 것:
- 같은 밀리초 안의 같은 크기 수정은 감지 못 함(내용 해시 없음)
- Flatpak은 자동 시작에 파일시스템 권한 사용(Background 포털은 D-Bus 의존성 필요)
- 실제 데스크톱에서 미확인: GNOME/KDE/Windows 창 위치, 트레이, Windows 실시간 크기 조절
- 기현님 결정 필요: 파일 이름 = 제목 대 고정 id(SUITE-PLAN), 밝은 테마 여부, 잠금의 KEK/DEK 규격, 모든 동작을 수정키 없이 하는 방법(CLAUDE.md 한 키 규칙)
