# Glasslet Clock 설계 (초안 4, 1차 구현 2026-12-02)

기준 문서: [SUITE-PLAN.md](SUITE-PLAN.md). 형식·원칙은 [MEMO-DESIGN.md](MEMO-DESIGN.md)와 같다. 검토 [CLOCK-DESIGN-REVIEW.md](CLOCK-DESIGN-REVIEW.md) 반영(초안 3), 기현님 다듬기 요청(2026-12-01) 반영(초안 4). 바뀐 점은 15절.

## 1. 원칙
1. **미려함**: Glasslet 테마(GlassWindow, 틴트, 불투명도, Calc의 글래스 버튼·글꼴·여백). 주인공은 **글래스 아날로그 시계**.
2. **심플·직관**: 기능은 많아도 첫 화면은 단순하게. 자주 쓰는 것은 한 번에, 고급 옵션(복잡한 반복, 음력)은 "더보기" 안에.
3. **연동**: Clock은 스위트의 **알림 담당**. Memo와는 1차부터 연동, Day·Todo는 약속(파일 형식·반복 규칙·열기 경로)을 먼저 고정해 두고 그 앱이 나오면 바로 붙는다.
- 영어·한국어. 애니메이션은 부드럽지만 빠르게(120~180ms, ease-out, 튐 없음).
- 시작 < 200ms. 상주(창 없음) 시 CPU 거의 0, 메모리 < 30MB. 창을 연 상태는 실측 후 목표를 정함.

## 2. 프로세스 모델 (트레이 상주, 기현님 2026-11-29)
- `glasslet-clock` 한 프로세스가 **트레이 상주**, 자동 시작 기본 켬(Linux autostart `--background`, Windows 시작프로그램, Flatpak은 Background 포털).
- `--background`로 뜨면 Slint 창을 만들지 않음(트레이 + 알림 엔진만). 창은 처음 열 때 만들고, 닫은 뒤 메모리가 목표를 넘으면 없앴다가 다시 만듦(실측 후 결정).
- **단일 인스턴스와 명령 전달 = Memo가 이미 쓰는 방식을 `glasslet-shell`로 옮겨 공용화**:
  - `instance.lock`에 OS 잠금(Linux `flock`, Windows 공유 금지 열기). 프로세스가 죽으면 OS가 풀어 주므로 오판 없음. 잠금을 못 잡으면 = 실행 중.
  - 명령은 **수신함 폴더** `<state>/clock/inbox/`에 한 줄 JSON 파일을 원자적으로 떨어뜨림(`{"v":1,"cmd":"show"}`, `{"cmd":"timer.start",…}`). 실행 중인 Clock이 폴더 감시로 읽고 지움. Memo의 `raise` 파일을 일반화한 것.
  - 이 방식이면 새 의존성(로컬 소켓 crate)이 필요 없고 Memo·Clock·Day·Todo가 같은 코드를 씀. 응답이 필요한 명령(CLI의 `timer ls` 등)은 `state.json`을 읽어 답함(Clock만 씀, 7절).
  - Windows `process_alive()` 임시 코드에는 의존하지 않음.
- **트레이가 없는 환경**(순정 GNOME, AppIndicator 확장 없음): D-Bus `org.kde.StatusNotifierWatcher`·`IsStatusNotifierHostRegistered` 확인 → 없으면 창을 닫을 때 숨기지 않고 최소화, ≡ 메뉴에 "종료", 처음 한 번 안내 토스트. 다시 실행하면 언제나 창이 앞으로(유령 프로세스 방지).
- 종료는 트레이·≡ "종료". 켜진 알람·도는 타이머가 있으면 확인 한 번.

## 3. 화면: 유리 타일 (기현님 2026-12-27, 시안 D)
창 하나, 탭 없음. 첫 화면에 모두 모으고, 타일 하나가 단추 하나다. 시안은 https://claude.ai/artifact/W9dUK5YXb87NvUWpD1tNvr 의 D 줄, 타일 모양은 디자인 시스템 `GlassTile`.

- **첫 화면**: 시계 타일(바늘 또는 플립) 하나와 작은 타일 넷(다음 알람, 타이머, 스톱워치, 세계 시계). 작은 타일을 누르면 그 화면이 오른쪽에서 들어온다. 비어 있으면 "새 알람"처럼 할 일을 적는다.
- **안쪽 화면** 넷: 알람, 타이머, 스톱워치, 세계 시계. 머리줄 왼쪽 단추가 ←로 바뀐다. ←, `Esc`, 안드로이드 뒤로, 오른쪽으로 밀기로 첫 화면에 돌아온다.
- **+**: 첫 화면에서는 만들 것을 고르는 메뉴(알람, 타이머, 스톱워치, 세계 시계), 안쪽 화면에서는 그 화면의 것을 바로 만든다.
- **반쯤 접은 자세**: 접힘선 위에는 시계만, 아래에는 작은 타일이나 고른 화면. 누르는 것은 모두 아래에 있다.
- **배치**: 칸이 낮고 넓으면 시계 타일이 왼쪽, 작은 타일이 오른쪽. 넓고 높이 420 이상인 창(두 칸)은 첫 화면이 남고, 고른 타일에 틴트 테두리가 서며, 그 화면이 옆이나 아래에 뜬다. 폭 260 또는 높이 300 미만이면 시계만 남는다. 760 px보다 넓은 칸에서는 카드와 글자가 최대 1.5배까지 커진다.
- **움직임**: 화면은 `move`로 미끄러지며 겹쳐 바뀐다. 타일은 누르면 97%로 줄고(`press`), 켜짐과 꺼짐은 색이 바뀐다(`hover`). 타이머 채움은 남은 만큼 내려간다.
- 처음 여는 창의 크기는 400×740. 저장된 크기가 있으면 그 크기를 쓴다.

### 3.1 시계: 아날로그가 주인공 (기현님 2026-12-01)
- 화면 가운데 **글래스 시계판**: 반투명 원판 + 가장자리 하이라이트(Calc 버튼과 같은 빛), 눈금은 12개 굵은 점 + 60개 가는 선, 숫자는 설정(없음 / 12·3·6·9 / 12개).
- 바늘: 시·분은 얇은 글래스 막대, 초침은 틴트 색 가는 선. 초침은 **부드럽게 쓸기**(기본) 또는 **똑딱**(설정). 쓸기는 창이 보일 때만 그리고(60fps 상한), 똑딱은 초당 1회 다시 그림.
- 날짜·요일과 **음력 날짜**(각각 켜고 끔)는 판 아래 한 줄. 판 안에 두면 바늘과 겹친다(2026-12-27). 다음 알람과 타이머는 자기 타일에 있다. 플립에서는 시와 분이 타일 두 장, 날짜와 초가 아랫줄 타일 두 장이다.
- **디지털은 보조**: 판 아래 작은 플립 카드 줄 `14 03 27`(설정에서 숨김 가능).
- **시계판 고르기**(2026-12-13, 2026-12-25 개편): 바늘(기본), 플립 시계(디지털). 플립 시계는 불투명한 카드 두 장(시, 분)과 작은 초 카드. 바뀔 때 위쪽 반이 접혀 내려오고 동작 줄이기면 바로 바뀐다. 카드 모양은 디자인 시스템 `FlipClock`. 바늘 시계판 아래 디지털 줄도 같은 카드를 작게 쓴다. 세그먼트 숫자 시계판은 없앴다. 설정 `face`(`analog`·`flip`, 옛 값 `digital`은 `flip`으로 읽음, PC 사이 동기화), 시계판 메뉴, 첫 화면의 `F`, `glasslet-cli clock face`로 바꾼다.
- 판 둘레에 다음 알람 위치를 작은 점으로 표시(12시간 안에 있는 것만), 마우스를 올리면 라벨.
- **오늘 한 줄**(연동, 6절): 판 아래 "다음: 14:00 회의 · 할일 마감 2개". 다른 앱이 없으면 줄이 없음.
- 세계 시계: 첫 화면 타일에는 들어가는 만큼 이름과 시각. 화면에는 도시마다 타일 하나(작은 아날로그 판, 시각, 도시 이름, 시차, 낮/밤은 판 밝기). 개수 제한 없음. + 로 추가, 검색은 영·한·초성. 주요 도시 약 200개 `영문 · 한글 · 국가 · IANA ID` 표 내장, 없으면 IANA ID 직접 입력.

### 3.2 알람: 개수 제한 없음
- 두 열(넓으면 더 많이)의 타일. 타일 = 라벨 · 시각 · 반복 요약("평일", "매월 마지막 금요일", "음력 매년 3.15") · 다음 울릴 때. **타일 전체가 켜기·끄기**이고 켜진 타일은 틴트로 꽉 찬다. 타일 안 연필 단추나 `E`로 고친다. 맨 위 "다음 알람: 내일 07:30 (16시간 후)", 맨 끝에 점선 "새 알람" 타일.
- **많아도 편하게**:
  - 정렬: 다음 울릴 순(기본) / 시각 순. 끈 알람도 켰을 때의 자리에 그대로 둔다(누른 타일이 옮겨 가지 않는다). 묶음 머리는 없다.
  - 검색칸(알람 10개 이상이면 나타남): 라벨·시각·초성.
  - 여러 개 선택(Shift/Ctrl+클릭) → 한꺼번에 켜기·끄기·삭제.
  - 목록은 보이는 줄만 그림(수천 개도 가볍게).
- **추가**: + → 시트(160ms). Calc 키패드로 숫자만(0730 → 07:30), 요일 칩, 라벨. 여기까지가 기본.
- **반복 "더보기"**(시트 안 펼침):
  - 매일 · 평일 · 주말 · 요일 고르기 · 1회(날짜)
  - N일마다 · N주마다(격주 포함) · 매월 D일(말일 포함) · 매월 N번째 X요일(마지막 포함) · 매년 M월 D일
  - **음력**: 매년 음력 M월 D일, 매월 음력 D일. 윤달: "평달만"(기본) / "윤달도". 그 달에 30일이 없으면 그달 마지막 날.
  - 예외: 공휴일 건너뛰기(한국, 8절), 다음 한 번만 건너뛰기, 시작일 · 끝날(또는 N회).
  - 미리보기: 시트 아래에 "다음 5번: 12/2(화), 12/4(목) …"를 바로 계산해 보여줌.
- **알람별 옵션**(더보기): 소리(내장 3종), 다시 알림 간격, 메모 붙이기(6.3절). 고르지 않으면 설정의 기본값.
- 목록 아래 **"다른 앱 알림"** 묶음: Memo(지금), Day·Todo(나중) 알림이 출처 아이콘과 함께 읽기 전용으로. 누르면 그 앱에서 열림.
- 삭제: 확인 없이 휴지통 + "되돌리기" 토스트, Ctrl+Z. 휴지통은 30일 보관.

### 3.3 타이머: 여러 개
- 고른 타이머는 큰 타일, 나머지는 두 열의 작은 타일. 남은 만큼 아래에서부터 틴트로 차 있고 줄어든다. 큰 타일에 재설정, +1, +5, 시작/멈춤. 프리셋은 화면 아래 큰 단추.
- 새 타이머: Calc 키패드로 시간(`2530` → 25:30), 라벨(선택). 프리셋(기본 1·3·5·10·25분, 사용자 추가·편집 가능, 길게 누르기 또는 `E`).
- 동시 개수 제한 없음. 남은 시간 순으로 정렬. 끝난 카드는 "끝남 2분 전"으로 남았다가 끄면 사라지거나(일회) 다시 시작(반복 타이머 선택).
- **반복 타이머**(예: 매 50분 스트레칭)는 카드 옵션 "끝나면 다시".
- +1분 · +5분 버튼, 라벨 칸에서 Enter = 시작.
- 트레이 툴팁에 가장 먼저 끝나는 타이머, 아이콘에 작은 링.

### 3.4 스톱워치: 여러 개
- 고른 스톱워치는 큰 타일(라벨, `00:12.34`), 그 아래 랩 타일, 나머지 스톱워치는 작은 타일. 화면 아래에 큰 단추 둘: 랩(멈춰 있으면 재설정)과 시작/정지.
- 개수 제한 없음. 여러 개를 동시에 돌릴 수 있음(예: 사람별·작업별 시간 재기).
- 랩: 구간·누적, 가장 빠른/느린 랩 색 표시. 복사(탭 구분)·CSV 내보내기.
- 동작 중에만 화면 갱신, 창이 가려지면 멈춤. 앱을 껐다 켜도 이어짐(5절).

### 3.5 울림 창
- 화면 가운데 GlassWindow(amber 틴트 고정), 항상 위, 크기 고정. 제목과 울린 시각을 크게 적은 타일 + 큰 타일 단추 **다시 알림** / **끄기**. 휴대폰에서는 끄기가 남은 자리를 다 차지한다. 연동 알림이면 **열기**, Todo면 **완료**. 메모가 붙은 알람이면 메모 첫 줄을 보여주고 "메모 열기".
- 포커스를 빼앗지 않음(Windows `HWND_TOPMOST` + `SWP_NOACTIVATE`, Linux 포커스 요청 없음). 사용자가 눌러야 키가 먹고, 표시 후 700ms는 키 무시. Enter = 끄기, S·Esc = 다시 알림.
- 동시에 여러 개: 창 하나, 가장 이른 것을 크게 + "외 2건" 펼치기 + "모두 끄기".
- 배경이 은은하게 숨쉬듯 밝아짐(2초 주기), 소리는 점점 커짐. 모션 줄임이면 정지.
- 시스템 알림도 함께: Linux는 끄기·다시 알림 버튼, Windows 1차는 버튼 없는 정보용 토스트(AUMID 등록 필수). 화면 잠금 중이면 알림 + 소리만(Linux `LockedHint` + `ScreenSaver.GetActive`, Windows WTS).
- 10분 응답 없으면 자동 정지, 목록에 "응답 없음".

### 3.6 키보드
`1`~`5` 첫 화면·알람·타이머·스톱워치·세계 시계, `←` `→` 이웃 화면(알람에서는 옆 타일), `↑` `↓` 위아래 타일, `Esc` 첫 화면, `+`/`N` 추가, `Space` 고른 카드 시작/정지, `L` 랩, `R` 재설정, `E` 편집, `/` 검색, `Delete` 삭제, `Ctrl+A` 전체 선택, `Ctrl+Z` 되돌리기, `Ctrl+,` 설정. 입력칸에 포커스가 있으면 한 글자 단축키는 꺼짐.

### 3.7 설정
언어 · 테마 · 12/24시간 · 시계판(숫자 표시, 초침 쓸기/똑딱, 디지털 줄, 음력 날짜) · 기본 소리·볼륨·다시 알림 간격 · 늦은 알람 허용 시간 · 공휴일 데이터 · 자동 시작 · "이 PC에서 알람 울림".

### 3.8 빼는 것
포모도로 전용 화면(반복 타이머로 대신), 사용자 소리 파일, 울림 기록 화면(CLI `history`로만), 바탕화면 위젯 창(좁힌 창으로 대신).

## 4. 반복 규칙과 음력
- 반복은 **RFC 5545 RRULE의 부분집합**으로 저장: `FREQ=DAILY|WEEKLY|MONTHLY|YEARLY`, `INTERVAL`, `BYDAY`(±n 포함), `BYMONTHDAY`(-1 = 말일), `BYMONTH`, `UNTIL`/`COUNT`, `EXDATE`. Day가 .ics로 그대로 주고받을 수 있게.
- 음력은 표준에 없으므로 확장 필드: `{"lunar":{"month":3,"day":15,"leap":"normal|both"}}` + `FREQ=YEARLY` 또는 `MONTHLY`. .ics로 내보낼 때는 `X-GLASSLET-LUNAR`와 함께 앞으로 10년의 양력 날짜를 `RDATE`로 펼쳐 다른 달력 앱에서도 보이게.
- **음력 변환**: 한국천문연구원(KASI) 음양력 기준 1900~2100년 표를 비트로 압축해 내장(수 KB). 외부 서버 조회 없음. 중국 음력과 날짜가 다른 해가 있으므로 한국 기준임을 명시하고 KASI 값과 대조 테스트.
- **공휴일**: 한국 공휴일(설·추석·대체공휴일 포함) 규칙 + 해마다 바뀌는 임시공휴일 목록 파일. 앱에 내장된 기본값 + 사용자가 덮어쓸 수 있는 `holidays.json`. 자동 갱신(네트워크)은 하지 않음(스위트 원칙: 네트워크는 calc 환율만). 
- 이 모두를 **공용 crate `glasslet-cal-core`**에 둠: 반복 규칙 계산, 음력 변환, 공휴일. Clock·Day·Todo(반복 할일)가 같은 코드를 씀 → Day·Todo 연동 준비의 핵심.

## 5. 시간 처리
- 시간 crate `jiff`(Linux 시스템 zoneinfo, Windows 내장 tzdb + IANA 매핑).
- 알람 = 벽시계 시각 + 반복 규칙 + 시간대 ID. 다음 시각은 매번 계산. 알람이 수천 개여도 "다음 울릴 것" 우선순위 큐만 유지하고, 파일이 바뀌거나 울린 뒤에만 다시 계산.
- 대기: `min(다음까지 남은 시간, 30초)`. 시각 점프: Linux `timerfd`(`TFD_TIMER_CANCEL_ON_SET`) + logind `PrepareForSleep(false)`, Windows `PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK)` + `PBT_APMRESUMEAUTOMATIC` + `WM_TIMECHANGE`. 시간대 변경 시 `jiff::tz::db().reset()` 후 다시 읽음.
- 놓친 알람: 허용 시간(기본 10분) 안이면 바로 울림("7분 늦음"), 넘으면 "놓친 알람" 알림. 같은 회차가 여러 번 놓쳤으면(긴 절전) 마지막 한 번만 알림.
- 서머타임: jiff `Disambiguation::Compatible`(RFC 5545). 없는 시각은 한 시간 뒤로, 두 번 있는 시각은 첫 번째만.
- 타이머: 끝나는 벽시계 시각 + 일시정지 시 남은 ms 저장. 스톱워치: 동작 중엔 단조 시계, 저장은 `{"acc_ms","run_since"}`. 둘 다 재시작해도 이어짐.

## 6. 연동
### 6.1 알림 폴더 (모든 앱 공통 약속)
```
<data>/glasslet/reminders/       # Linux ~/.local/share, Windows %APPDATA%
  memo.json  day.json  todo.json # 각 주인 앱만 씀
  clock.json                      # Clock 알람(같은 형식 + rrule/lunar)
  acks/<기기 id>.json             # 그 PC의 Clock만 씀
  .trash/
```
- 항목: `{"v":1,"id":"…","at":"2026-12-01T13:50:00+09:00","title":"회의","note":"…","open":{"app":"memo","id":"업무/회의 메모.md"},"actions":["done"]}`.
  - 반복은 주인 앱이 다음 회차를 다시 씀(Clock 알람만 규칙을 직접 가짐). 단, 주인 앱이 꺼져 있어도 반복이 끊기지 않도록 항목에 `rrule`을 넣을 수도 있음 → 이 경우 Clock이 다음 회차를 계산(4절의 같은 crate).
- acks: 키 `출처:id@원래 at`, 상태 `done|dismissed|snoozed|missed`. 주인 앱은 읽기만 하고 자기 파일을 정리. Clock이 원본이 사라졌거나 `at`이 바뀐 ack를 청소, 30일 지난 것도 청소. 다시 알림 중 원본이 취소·변경되면 다시 알림도 취소.
- 감시는 `reminders/` 폴더 전체(`notify` + `notify-debouncer-full` 약 100ms).
- "열기"는 명령 문자열이 아니라 `{"app","id"}`. 허용 목록(`memo`·`day`·`todo`)으로 실행파일을 고르고 `--open -- <id>`로만 실행. id는 길이 제한, 제어 문자·절대 경로·`..` 거부. 실행파일은 `current_exe()` 옆 먼저, 없으면 PATH. 앱이 켜져 있으면 그 앱의 수신함으로 `{"cmd":"open","id":…}`.
- 형식·검증·acks·수신함은 `glasslet-shell`의 `reminders`·`instance` 모듈로 모든 앱이 공유, 버전 필드는 테스트로 고정.

### 6.2 Memo (1차부터)
- 메모 창 `…` 메뉴 **"알림 설정"** → Clock과 같은 키패드 시트(`glasslet-ui::TimeKeypad`, 반복 "더보기"까지 같은 부품) → `memo.json`. Memo의 id는 데이터 루트 기준 상대 경로.
- 메모 파일 이름이 바뀌거나 옮겨지면 Memo가 이미 하는 rename 추적에 맞춰 `memo.json`의 `id`도 고침(주인 앱 책임).
- 메모를 휴지통에 넣으면 그 알림도 Memo가 지움, 되돌리면 복구.
- 울림 → **열기** = 그 메모 창이 앞으로(숨김이었으면 다시 띄움). Memo의 `raise`를 `{"cmd":"open","id"}`로 확장.
- 메모 창 위 띠에 작은 종 아이콘 + 다음 알림 시각(알림 있는 메모만).

### 6.3 Clock → Memo
- 알람에 **메모 붙이기**: 알람 시트 더보기에서 메모 고르기(검색) 또는 "새 메모". 울릴 때 메모 첫 줄을 보여주고 "메모 열기". 알람에는 메모 id만 저장(내용 복사 없음).
- 스톱워치 랩·타이머 기록을 "메모로 보내기": md 표로 새 메모를 만듦(Memo의 CLI `memo new`와 같은 core 함수 사용).

### 6.4 Day·Todo 준비 (앱이 나오면 바로 붙도록 지금 고정할 것)
> [!note] Day·Todo 설계(2026-12-02)로 바뀐 점은 [DAY-TODO-CONTRACT.md](DAY-TODO-CONTRACT.md) 10절이 우선한다: Clock은 `glasslet-day-core`·`glasslet-todo-core`를 링크해 마감·일정을 읽고, 최종 ack를 쓴 뒤와 하루 한 번 각 core의 `reminders::sync()`를 부르며, 울림 창의 "완료"는 `todo_core::done(id, expect_due)`를 직접 부른다. sync는 끝나지 않은 지난 항목을 ack와 상관없이 남겨(acks를 읽지 않음, 키가 살아 있어 ack도 남음) 다시 알림·놓침·닫음을 지키고, 항목에 `rrule`을 넣지 않는다. 6.1의 `open.id`는 `<id>@<회차>`, ack 키도 회차를 담는다. 변경 감지는 1초 mtime 확인(`notify` 의존성 없음).
- 파일: `day.json`·`todo.json` 형식과 acks 처리 = 6.1 그대로.
- 반복·음력·공휴일 = `glasslet-cal-core`(4절). Day의 반복 일정·음력 생일, Todo의 반복 할일이 같은 규칙과 같은 문구("매월 마지막 금요일")를 씀.
- 시간 입력 = `TimeKeypad` 공용 부품.
- 열기 = `glasslet-day --open -- <id>`, `glasslet-todo --open -- <id>`, 수신함 `{"cmd":"open"}`.
- 할일 → 타이머: Todo가 Clock 수신함에 `{"cmd":"timer.start","dur":"25m","label":"보고서 쓰기","link":{"app":"todo","id":…}}`. 타이머가 끝나면 울림 창에 "할일 완료" 버튼.
- 첫 화면 "오늘 한 줄", 시계판 둘레 점(다음 12시간)에 Day 일정·Todo 마감도 같이 표시(Clock이 `day-core`·`todo-core`의 기간 읽기 함수로 가져옴, 데이터가 없으면 빈 결과. [DAY-TODO-CONTRACT.md](DAY-TODO-CONTRACT.md)).
- Day·Todo가 아직 없어도 Clock은 그대로 동작하고, 해당 파일이 생기는 순간 붙음.

## 7. 데이터와 경로
```
설정 (기계마다)   ~/.config/glasslet/clock/settings.json            Windows %APPDATA%\glasslet\clock\
데이터 (동기화 가능) <data>/glasslet/reminders/clock.json 등 (6.1)
               <data>/glasslet/clock/presets.json, cities.json, holidays.json
런타임 (이 PC만)  ~/.local/state/glasslet/clock/state.json, instance.lock, inbox/   Windows %LOCALAPPDATA%\glasslet\clock\
```
- `clock.json` 알람 항목 추가 필드: `"time":"07:30","tz":"Asia/Seoul","rrule":"FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR","lunar":null,"skip_holidays":false,"skip_next":false,"on":true,"sound":"glass","snooze":5,"memo":null`.
- `state.json`(Clock만 씀): 타이머들 `{id,label,dur_ms,ends_at|remain_ms,repeat,link}`, 스톱워치들 `{id,label,acc_ms,run_since,laps[]}`, 다시 알림 대기, 기기 id.
- 쓰기 규칙: `clock.json`은 GUI와 CLI가 함께 쓸 수 있음 → `DirLock` + 원자적 저장 + mtime으로 다시 읽기(스위트 공통). `state.json`은 Clock만 쓰고 CLI는 수신함으로 요청.
- `paths`에 `data_root()`(`GLASSLET_DATA_DIR`)와 `state_root()`(`GLASSLET_STATE_DIR`) 추가.
- 잘못된 JSON은 덮지 않고 `*.bad-날짜`로 보존 후 토스트.

## 8. 소리
- 내장 3종은 코드 합성 또는 아주 짧은 WAV. `rodio`(`default-features=false`, playback만).
- 울릴 때만 출력 장치를 열고 끝나면 바로 닫음(상주 중 오디오 서버를 깨우지 않음, 블루투스 장치 변경 대응).
- 여러 개가 동시에 울려도 소리는 하나(가장 최근 알람의 소리).
- 실패하면 시스템 알림 소리로 대체. Linux 빌드에 `libasound2-dev`.

## 9. 디자인 메모
- 시계판: 원판은 Calc 표시창 유리와 같은 반투명 + 위쪽 하이라이트, 바늘 끝은 둥글게, 바늘 그림자 1px. 라이트/다크 테마에서 바늘·눈금 대비를 따로 정함(LIGHT-THEME-DESIGN과 맞춤).
- 바늘 움직임: 분침도 초침에 맞춰 연속 이동(쓸기 모드). 시각을 크게 바꾸면(시간대 변경) 바늘이 180ms로 돌아감.
- 숫자(디지털 줄, 타이머, 스톱워치)는 Calc 표시창 글꼴. `Digital-7 Mono`(개인용 프리웨어)는 2026-12-10에 DSEG(OFL 1.1)로 만든 `Glasslet LCD`로 바뀌었다(`tools/fonts/make-lcd.py`).
- 울림 창만 amber 고정. 타일·스위치·칩·키패드는 Calc 글래스 버튼과 같은 효과.
- 빈 상태: 알람·타이머·스톱워치가 없으면 점선 "추가" 타일 하나.
- 애니메이션: 화면 바꾸기 `move`, 타일 누름 `press`, 시트 160ms, 카드 추가·삭제 140ms(높이 접힘), 토스트 120ms. 연속 애니메이션은 초침 쓸기·타이머 채움·울림 숨쉬기뿐, 창이 보일 때만.

## 10. CLI: `glasslet-cli clock`
공통: `--json`, `--config-dir`, `--data-dir`, 종료 코드 0 성공 / 1 오류 / 2 사용법 / **3 Clock이 실행 중이 아님**(명령이 실행 중인 Clock을 필요로 할 때). id는 앞부분만 써도 됨(겹치면 2).

```
clock now [--tz ZONE]... [--lunar] [--format FMT]   지금 시각(여러 시간대, 음력)
clock lunar 2026-12-01 | clock lunar --to-solar 10.12 [--year 2026] [--leap]
clock holidays [--year 2026]

clock alarm ls [--all|--on|--off] [--today|--week] [--sort next|time] [--search Q]
clock alarm add 07:30 [--label L]
      [--days mon-fri|daily|weekend|mon,wed] [--date 2026-12-24]
      [--every 2w|3d] [--monthly 15|last|"3rd tue"|"last fri"] [--yearly 03-15]
      [--lunar 03-15 [--leap both]] [--rrule "RRULE"]
      [--until DATE|--count N] [--skip-holidays] [--tz ZONE]
      [--sound glass|chime|beep] [--snooze 5] [--memo PATH] [--off] [--dry-run]
clock alarm edit ID [add와 같은 옵션]
clock alarm on|off|rm|restore ID...           여러 id 한 번에
clock alarm skip ID                            다음 한 번 건너뛰기
clock alarm next [--count 5] [ID]              다음 울릴 시각 미리보기
clock alarm import FILE.json / export            (0.4.2: JSON만, .ics는 남은 일)

clock timer start 25m [--label L] [--repeat] [--link todo:ID] [--start-app]   ※ 3
clock timer ls | pause|resume|stop|reset|rm ID | add-time ID +5m   ※ 3 (ls는 상태 파일 읽기. stop은 원래 길이로 멈춤, rm은 삭제)
clock stopwatch start [--label L] | lap|stop|resume|reset|rm ID | ls [--laps] [--csv]   ※ 3

clock remind "약 먹기" --at 21:00 | --in 30m [--memo PATH]   1회 알림(clock.json)
clock reminders ls [--source memo|day|todo|clock] [--upcoming 24h]   모든 출처 합쳐 보기
clock history [--since 7d] [--json]            울림·놓침·끄기 기록
clock snooze-all 1h | clock resume-all         모든 알람 잠시 끄기
clock doctor                                   실행 여부, 트레이, 알림, 소리 장치, 경로 점검
```
- `alarm add`는 저장 후 "다음: 12/2(화) 07:30"을 출력. Clock이 꺼져 있으면 stderr로 "울리지 않습니다" 경고(종료 코드 0).
- 시간 입력은 `07:30`, `7:30pm`, `오후 7시 30분`, `0730` 모두 허용. 기간은 `25m`, `1h30m`, `90s`, `1:30:00`.
- `--json` 출력 형식은 저장 형식과 같은 필드 이름, 테스트로 고정.
- ※ 3 표시 명령은 수신함으로 보내고 최대 2초간 `state.json` 변화를 기다려 결과를 출력. `--start-app`이면 Clock을 띄운 뒤 보냄.

## 11. crate
- `glasslet-cal-core`(새 공용): 반복 규칙(RRULE 부분집합), 음력 변환(KASI 표), 공휴일, 반복 문구(한·영). Clock·Day·Todo 공유.
- `glasslet-clock-core`: 알람 모델, 다음 시각 큐, 놓침 판정, 타이머·스톱워치 상태, 저장 형식. 현재 시각은 `Clock` trait로 주입.
- `glasslet-shell`에 추가: `instance`(Memo 것 이전 + 수신함), `reminders`, 트레이 호스트 감지, 시스템 알림, 절전·잠금·시각 변경 이벤트, `paths::data_root/state_root`.
- `glasslet-ui`에 추가: `TimeKeypad`(반복 더보기 포함), 글래스 링, 글래스 시계판(세계 시계 작은 판·울림 창에서도 재사용).
- `glasslet-clock`: Slint UI, 울림 창, 소리.
- 의존성(크기 확인 후): `jiff`, `zbus`(이미 있음), `notify-rust`, `windows`, `notify` + `notify-debouncer-full`, `rodio`(playback), 트레이는 Slint 내장 `SystemTrayIcon`(시험으로 확인) 또는 `tray-icon`(`ksni`).

## 12. 단계
- **1차 (clock-v0.1)**: 트레이 상주·자동 시작·instance/수신함, 아날로그 시계판(+디지털 줄, 음력 날짜, 세계 시계), 알람 무제한(기본 반복 + 더보기 반복 + 음력 + 공휴일 건너뛰기), 다중 타이머, 다중 스톱워치, 울림 창 + 시스템 알림, 놓친 알람, reminders·acks, **Memo 연동(6.2·6.3)**, `glasslet-cli clock` 전체(10절).
- **2차**: OS 예약 백업(앱이 꺼졌을 때 대신 울림: systemd 사용자 타이머·작업 스케줄러. 절전 깨우기는 Windows만 시도), Windows 토스트 버튼, .ics 가져오기·내보내기.
- Day·Todo: 각자 1차에 reminders 쓰기, `glasslet-cal-core`, `TimeKeypad`, 열기 경로 포함(6.4).

## 13. 테스트
- cal-core: RRULE 부분집합(격주·말일·N번째 요일·UNTIL/COUNT·EXDATE), 음력↔양력 1900~2100 KASI 대조(윤달, 30일 없는 달), 공휴일(대체공휴일), 반복 문구 한·영.
- clock-core: 다음 시각 큐(알람 10,000개에서 1ms 안), 벽시계 점프·절전 8시간 후 놓침 판정(마지막 한 번만), 서머타임 두 경우, 타이머 일시정지·재시작 복원, 스톱워치 다중·일시정지·벽시계 점프 무관.
- reminders: 형식 왕복(버전 고정), 열기 검증, acks 키·청소·재시작 중복 울림 없음·다시 알림 중 원본 취소, 기기별 acks, Memo rename 후 id 추적, 잘못된 JSON 보존.
- instance: 두 번째 실행 → show, 수신함 명령, 비정상 종료 직후 재시작(Windows 포함).
- CLI: 모든 하위 명령 `--json` 스냅샷, 시간·기간 입력 형식, 종료 코드 0/1/2/3.
- UI: 헤드리스 sway 스크린샷(시계판 라이트/다크, 화면 5개, 알람 500개 목록, 반복 더보기, 울림 창·동시 울림, 채움 0%·100%), 울림 창 700ms 키 무시.
- Windows CI: core·CLI·instance. 실기기: 토스트(AUMID), Modern Standby 복귀, 포커스 비탈취. 메모리 실측.

## 14. 결정
1. ~~알람 상주 방식~~ → 트레이 상주, OS 예약 백업은 2차(기현님 2026-11-29).
2. 개발 순서: Clock을 Day·Todo보다 먼저(제안, 알림 허브·cal-core를 먼저 고정).
3. ~~타이머·스톱워치 한 탭~~ → 다중이 되면서 탭 분리(기현님 2026-12-01 요청에 따름).
4. 놓친 알람 허용: 10분(제안) / 30분 / 항상 울림.
5. ~~Flatpak·Snap~~ → `glasslet-suite` 패키지 하나(기현님 2026-11-29).
6. 음력 윤달 기본: 평달만 울림(제안, 한국 생일·제사 관습) / 윤달도.
7. 수신함 폴더 방식(제안, Memo와 같은 방식, 새 의존성 없음) / 초안 3의 로컬 소켓.

## 15. 바뀐 점
- 전면 재디자인(기현님 2026-12-27, 시안 D 유리 타일): 탭을 없애고 첫 화면에 시계와 타일 넷 / 세계 시계 화면 신설 / 알람 타일 전체가 켜기·끄기, 묶음 머리 없앰 / 타이머는 링 대신 채움 / 날짜는 판 밖으로 / 울림 창과 안드로이드 위젯도 타일.
- 1차 구현(2026-12-02, devel): 설계와 다르게 한 것과 그 이유.
  - 음력 표는 **1900~2050**. KASI 기준 원 데이터(`korean_lunar_calendar`, MIT)가 2050에서 끝나서, 다른 나라 표로 채우지 않았다. 범위 밖은 `None`.
  - 공휴일: 2026년부터 노동절(5/1)·제헌절(7/17)이 공휴일(대체공휴일 포함). 임시·선거 공휴일은 2024~2026 내장, 그 밖은 `holidays.json`.
  - 소리: `rodio` 대신 코드로 만든 짧은 WAV를 시스템 재생기(`pw-play`/`paplay`/`aplay`, Windows는 SoundPlayer)로 튼다. 오디오 라이브러리 없이 크기·유휴 전력 이득. 시험 실행(폴더 덮어쓰기)에서는 무음.
  - 시스템 알림: `notify-rust` 대신 이미 있는 `zbus`로 직접(버튼 끄기·다시 알림). 폴더 감시는 `notify` 대신 1초 mtime 확인(Memo와 같은 방식).
  - 울림 창 색: 스위트 틴트가 여섯으로 정해져서 amber 대신 **autumn**.
  - 알람 삭제는 휴지통(`reminders/.trash/clock.json`, 30일) + 되돌리기.
  - Memo "알림 설정": 빠른 선택(10분·30분·1시간 뒤, 오늘 저녁, 내일 아침)은 `memo.json`, "다른 시각·반복…"은 Clock의 알람 시트를 열어 메모를 붙인 알람(`clock.json`)으로 만든다(반복·음력을 다 쓰게).
  - `--background`에서도 창(Slint)은 만들어 두고 보이지만 않는다. 숨김·최소화 중에는 그리기 타이머를 멈춰 CPU ≈0(헤드리스 실측 0.1%).
  - 알람 목록은 보이는 줄만 그리지 않는다(가상화 없음). 500개에서 릴리스 빌드는 매끄럽고, 디버그 빌드는 느리다.
  - 메모를 붙인 Clock 알람(`clock.json`)은 메모 이름이 바뀌거나 옮겨져도 따라가지 않는다(단일 쓰기 원칙: `clock.json`은 Clock만 씀). Memo의 빠른 알림(`memo.json`)은 따라간다.
  - 타이머·스톱워치 시계는 Linux `CLOCK_BOOTTIME`(절전 중에도 흐르고 시각 변경에 안 흔들림).
  - 2차로 미룸: OS 예약 백업, Windows 토스트 버튼, .ics 가져오기·내보내기, 화면 잠금 감지, timerfd·logind 즉시 재계산(30초 상한 대신 1초 점검이라 점프·절전 복귀는 1초 안에 잡힘).
- 초안 4(기현님 2026-12-01): 시계는 아날로그가 주인공, 디지털은 보조 줄 / 알람 무제한(묶음·검색·여러 개 선택) / 반복 규칙 확장(RRULE 부분집합) / 음력 반복·음력 날짜 표시 / 다중 타이머·다중 스톱워치, 탭 4개로 / Memo 연동 구체화(알림 설정, 메모 붙이기, 랩 기록 보내기) / Day·Todo 준비 항목 고정, 공용 `glasslet-cal-core` 신설 / CLI 세밀화 / 단일 인스턴스는 Memo의 잠금 + 수신함 방식으로(로컬 소켓 대신).
- 초안 3(2026-11-29): 검토서 반영(acks 단일 쓰기·청소, 트레이 없음 대응, 울림 창 포커스 비탈취, jiff, 절전 API, rodio 축소, 열기 보안, 경로 분리 등).
