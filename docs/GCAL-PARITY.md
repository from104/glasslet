# Day = 구글 캘린더, Todo = 구글 Tasks: 조작·동기화·전체 화면 계획

2026-12-06. 상태: **계획(구현 전)**. 기현님 결정이 필요한 곳은 **[결정]** 으로 표시했다.
이 문서가 확정되면 DAY-DESIGN §9·§10, TODO-DESIGN §10, DAY-TODO-CONTRACT §10.7을 이 문서대로 고친다.

목표 셋.
1. Day는 구글 캘린더(웹)의 키보드·마우스 조작을 그대로 낸다. Todo는 구글 Tasks의 것을 낸다. 조작만 따른다. 구글 상표·아이콘·색 이름은 쓰지 않는다.
2. Day ↔ Google Calendar API, Todo ↔ Google Tasks API 양방향 동기화. 내장 OAuth 클라이언트(3b1a24c)로 브라우저 로그인만.
3. Day·Todo 전체 화면. `glasslet_shell::native`에 한 번만 만든다. 키 `F11` + 보이는 버튼. 부드럽게.

근거 표기: `파일:줄`은 2026-12-06 devel `4c7c9aa` 기준. "미확인"은 실제로 돌려 보지 않은 것.

---

## A. 구글의 조작 목록

### A.1 구글 캘린더 키 (공식 도움말)
출처: support.google.com/calendar/answer/37034 (2026-12-06에 읽음). 표의 "공식"은 이 쪽에 있는 줄이다.

| 키 | 동작 | 출처 |
|---|---|---|
| `j` 또는 `n` | 다음 기간 | 공식 |
| `k` 또는 `p` | 이전 기간 | **공식 쪽에는 줄이 없다.** 앱 안 `?` 목록의 것(널리 알려짐, 이번에 직접 확인 못 함) |
| `r` | 새로 고침 | 공식 |
| `t` | 오늘 | 공식 |
| `+` | "캘린더 추가" 칸으로 | 공식 |
| `/` | 검색 칸 | 공식 |
| `s` | 설정 | 공식 |
| `g` | 날짜로 가기 | 공식 |
| `1` `d` · `2` `w` · `3` `m` · `4` `x` · `5` `a` | 일 · 주 · 월 · 맞춤(4일) · 일정표 | 공식 |
| `c` | 새 일정 만들기 | 공식 |
| `e` | 일정 자세히 | 공식 |
| `Backspace` 또는 `Delete` | 일정 지우기 | 공식 |
| `z` | 되돌리기 | 공식 (`Ctrl+Z`는 공식 쪽에 없음) |
| `Ctrl+S` | 저장(자세히 화면에서) | 공식 |
| `Esc` | 자세히 화면에서 격자로 | 공식 |
| `?` | 단축키 목록 | 공식(본문 문장) |
| `Ctrl+Alt+.` `Ctrl+Alt+,` | 옆 패널(Tasks·Keep)로 | 공식. Glasslet에는 해당 없음 |
| `q` | 빠른 추가 | **공식 쪽에 없음**(옛 기능, 미확인) |
| `y` (`6`) | 연 보기 | **공식 쪽에 없음**(앱 안 목록, 미확인) |

- 구글은 설정에서 단축키를 켜야 한다. Glasslet은 항상 켜져 있다.

### A.2 구글 캘린더 마우스 (관찰된 제품 동작, 도움말 쪽의 사실이 아님)
구현 전에 실제 화면에서 한 번씩 확인한다(체크리스트 G.3).

| # | 동작 |
|---|---|
| M1 | 빈 격자 칸 클릭 = 그 시각에 **빠른 만들기 팝오버**(제목 칸, 저장, "옵션 더보기", ×) |
| M2 | 빈 격자를 세로로 끌기 = 그 범위로 빠른 만들기 팝오버(끄는 동안 유령 블록, 15분 맞춤) |
| M3 | 일정 클릭 = **자세히 팝오버**(제목·시각·캘린더, 연필=고치기, 휴지통, ⋮, ×) |
| M4 | 일정 더블클릭 = 전체 편집 화면 |
| M5 | 일정 몸통 끌기 = 옮기기(세로 = 시각, 가로 = 날). 놓으면 저장 + "되돌리기" 토스트 |
| M6 | 일정 아래 가장자리 끌기 = 길이 바꾸기 |
| M7 | 종일 띠: 빈 곳 클릭 = 종일 일정 만들기, 가로로 끌기 = 여러 날, 칩 끌기 = 날 옮기기 |
| M8 | 종일 띠 ↔ 시간 격자 사이로 끌기 = 종일 ↔ 시각 일정 바꾸기 |
| M9 | 월 보기: 빈 칸 클릭 = 종일 빠른 만들기, 칸을 가로질러 끌기 = 여러 날 일정, 칩을 다른 날로 끌기 = 옮기기 |
| M10 | 월 보기 "N개 더" 클릭 = 그날 목록 팝오버. 날짜 숫자 클릭 = 일 보기 |
| M11 | 반복 일정을 옮기거나 지우면 범위(이 일정 / 이후 모두 / 모두)를 묻는다 |
| M12 | 일정 오른쪽 클릭 = 작은 메뉴(색·지우기) |
| M13 | 휠: 격자는 세로 스크롤, 월 보기는 달 넘기기 |
| M14 | 옆 패널: 작은 달력 클릭 = 그날로, 캘린더 체크 = 보이기/숨기기, "만들기" 버튼 |
| M15 | 머리 줄: 오늘 · ‹ › · 보기 고르기 · 검색 · 설정 |
| M16 | 팝오버는 Esc·바깥 클릭·×로 닫힌다 |

### A.3 구글 Tasks 키 (공식 도움말)
출처: support.google.com/tasks/answer/7675630 (2026-12-06에 읽음). 표 전체가 공식이다.

| 키 | 동작 |
|---|---|
| `Enter` | 할 일 만들기 / 아래에 추가(메모 칸 제외) / 고치기 끝 |
| `Esc` | 고치기 끝 |
| `Space` | 완료 |
| `Ctrl+]` · `Ctrl+[` | 들여쓰기(하위 할 일로) · 내어쓰기 |
| `Ctrl+Alt+Enter` | 하위 항목 추가 |
| `.` 또는 `v` | 더보기 메뉴 · 다른 목록으로 |
| `Ctrl+↑` · `Ctrl+↓` | 한 칸 위·아래로 |
| `Ctrl+Shift+↑` · `Ctrl+Shift+↓` | 맨 위·맨 아래로 |
| `s` `+` `=` | 별 붙이기 |
| `s` `-` | 별 떼기 |
| `Home` · `End` | 첫 · 마지막 고르기 |
| `Ctrl+P` | 목록 인쇄 |
| `!` | 스팸 신고 |
| `Ctrl+/` | 단축키 목록 |
| `Ctrl+Z` | 되돌리기 |

### A.4 구글 Tasks 마우스 (관찰된 제품 동작)

| # | 동작 |
|---|---|
| T1 | 맨 위 "할 일 추가" 줄 클릭 = 새 줄이 제자리에서 열린다 |
| T2 | 제목 클릭 = **제자리 고치기**. 고치는 줄 아래에 세부정보·날짜 칸이 함께 열린다 |
| T3 | 동그라미 클릭 = 완료(줄이 "완료됨" 묶음으로, "실행취소" 토스트) |
| T4 | 줄 위에 오면 별 · ⋮ 메뉴(지우기, 하위 할 일 추가, 목록 옮기기) |
| T5 | 줄 끌기 = 순서 바꾸기. 다른 줄 아래 오른쪽으로 끌기 = 하위 할 일 |
| T6 | (큰 화면) 다른 목록 칸으로 끌기 = 목록 옮기기 |
| T7 | 날짜 칩 클릭 = 날짜·시각·반복 고르기 |
| T8 | "완료됨(N)" 묶음 접기·펴기. 완료 줄의 휴지통 |
| T9 | 목록 ⋮ 메뉴: 정렬(내 순서 · 날짜 · 별표 · 제목), 이름 바꾸기, 목록 지우기, 완료된 것 모두 지우기 |
| T10 | 옆줄: 모든 할 일 · 별표 · 목록 체크 · 새 목록 만들기 |

---

## B. 지금의 Glasslet과 견주기

### B.1 Day 키 (코드가 기준. DAY-DESIGN §9는 낡았다: 코드는 이미 `1`~`5`·`D W M X A`가 구글식, `main.rs:1384-1388`)

| 구글 | 지금 | 근거 | 계획 |
|---|---|---|---|
| `1 d` `2 w` `3 m` `4 x` `5 a` | 있음 | `crates/glasslet-day/src/main.rs:1384-1388` | 그대로 |
| `t` | 있음 | `main.rs:1389` | 그대로 |
| `j` `n` 다음 | **없음**. `n`은 새 일정 | `main.rs:1442`, `ui/app.slint:320`(`+`→`n`) | `j` `n` = 다음 기간 |
| `k` `p` 이전 | **없음**. `k`는 할일 마감 토글 | `main.rs:1491` | `k` `p` = 이전 기간 |
| `r` 새로 고침 | 부분: `F5`만 | `ui/app.slint:280` | `r` = 지금 동기화(+ 화면 다시 그리기) |
| `+` 캘린더 추가 | 다름: 빠른 추가 | `ui/app.slint:320` | `+` = 캘린더 패널을 열고 "계정·캘린더 추가" 줄에 포커스 |
| `/` | 있음 | `ui/app.slint:321`, `main.rs:1470` | 그대로 |
| `s` 설정 | 없음(`Ctrl+,`만) | `ui/app.slint:296` | `s` 추가, `Ctrl+,` 유지 |
| `g` | 있음 | `main.rs:1466` | 그대로 |
| `c` 만들기 | 다름: 캘린더 패널 | `main.rs:1471` | `c` = 새 일정(M1의 빠른 만들기 팝오버, 고른 날·시각) |
| `e` 자세히 | 있음(시트) | `main.rs:1443` | 그대로. 팝오버가 열려 있으면 시트로 넘어간다 |
| `Backspace` `Delete` | 부분: `Delete`만 | `ui/app.slint:317`, `main.rs:1460` | `Backspace` 추가 |
| `z` 되돌리기 | 부분: `U`·`Ctrl+Z` | `ui/app.slint:276,294`, `main.rs:1464` | `z` 추가. `U`·`Ctrl+Z`·`Ctrl+Y` 유지 |
| `Ctrl+S` 시트 저장 | 미확인 | `src/sheet.rs` | 없으면 추가(시트가 열려 있을 때만) |
| `Esc` | 있음 | `ui/app.slint:283-291` | 팝오버가 Esc 순서의 맨 위 |
| `?` 단축키 | 없음(`F1`만) | `ui/app.slint:279` | `?` 추가 |
| `q` 빠른 추가(비공식) | 없음 | – | `q` = 자연어 빠른 추가 줄(지금 `N`이 하던 것) |
| `y` 연 보기(비공식) | 없음 | – | 이번에 안 함. 키만 비워 둔다 |

### B.2 Day 마우스

| 구글 | 지금 | 근거 | 계획 |
|---|---|---|---|
| M1 빈 칸 클릭 → 팝오버 | **없음**. 클릭은 고르기, 더블클릭이 만들기 | `ui/grid.slint:205-210` | 클릭 = 빠른 만들기 팝오버. 키 커서(슬롯)는 화살표로만 |
| M2 빈 격자 끌기 | **없음**(끌기 처리 자체가 없다) | `ui/grid.slint:205-210` | 새로: 끌기 → 유령 블록 → 팝오버 |
| M3 일정 클릭 → 자세히 팝오버 | **없음**. 클릭 = 고르기 | `ui/grid.slint:263`, `ui/parts.slint:340` | 새 부품 `EventPopover`(고치기·휴지통·⋯·×). 클릭은 고르기 + 팝오버 |
| M4 더블클릭 = 편집 | 있음 | `ui/grid.slint:264,173`, `ui/parts.slint:341` | 그대로 |
| M5 일정 끌어 옮기기 | **없음**. `pointer-event`는 오른쪽 클릭만 | `ui/grid.slint:259-265` | 새로. 문턱은 Memo 값(`b4ae6dd`), 15분 맞춤 **[결정 D3]** |
| M6 아래 가장자리로 길이 | **없음** | 위와 같음 | 블록 아래 8px 손잡이 |
| M7 종일 띠 끌기·클릭 | **없음**. 칩은 클릭·더블클릭·오른쪽 클릭만, 빈 띠는 아무것도 안 함 | `ui/grid.slint:168-174` | 새로 |
| M8 띠 ↔ 격자 | 없음 | – | 2차(M5~M7 뒤) |
| M9 월 보기 끌기 | **없음**. 칸은 클릭·오른쪽 클릭만 | `ui/parts.slint:244-249` | 칸 끌기 = 여러 날 만들기, 칩 끌기 = 옮기기. 빈 칸 클릭 = 팝오버 |
| M10 "N개 더"·날짜 숫자 | 부분: 칸 `Enter`·클릭이 그날 목록 팝업. 격자 머리 클릭은 있음 | `main.rs:1432-1437`, `ui/grid.slint:130` | 월 칸의 날짜 숫자 클릭 = 일 보기 |
| M11 반복 범위 묻기 | 있음(지우기·옮기기) | DAY-DESIGN §16, `main.rs:1460-1462` | 끌기도 같은 길을 탄다 |
| M12 오른쪽 클릭 메뉴 | 있음 | `ui/grid.slint:170,261`, `ui/parts.slint:246` | 그대로 |
| M13 휠 | 문서에는 있음. 코드 미확인 | DAY-DESIGN §10 | 확인 후 맞춘다 |
| M14 옆 패널 | 부분: 캘린더 패널(`C`). 작은 달력 없음 | `main.rs:1471-1474` | 넓은 창·전체 화면에서 옆 패널 고정(작은 달력 + 캘린더 목록) |
| M15 머리 줄 | 있음(보기 칩, 오늘) | `ui/app.slint:440-448` | 전체 화면 버튼 추가(E) |
| M16 팝오버 닫기 | 공용 규칙 있음 | DAY-DESIGN §11 | 새 팝오버도 같은 규칙 |

- **가장 큰 구멍은 끌기다.** Day의 `.slint`에는 `moved`·끌기 처리가 한 줄도 없다(`rg 'pointer-event' crates/glasslet-day/ui`: 다섯 곳 모두 오른쪽 클릭용).
- 끌 수 없는 날을 위해 `V`·`E`·`[` `]`·`Alt+화살표`는 그대로 둔다. 끌기와 같은 core 함수(`move_step`·`resize`, `main.rs:1346-1353,1502-1503`)를 부른다.

### B.3 Todo 키 (코드: `crates/glasslet-todo/src/main.rs:1868-1978`, 도움말 표 `src/pages.rs:11-34`)

| 구글 Tasks | 지금 | 근거 | 계획 |
|---|---|---|---|
| `Enter` 만들기·아래에 추가 | 다름: 고른 줄의 자세히 | `main.rs:1961` | **[결정 T1]** 줄에서 `Enter` = 제자리 제목 고치기, 고치는 중 `Enter` = 저장하고 아래에 새 줄 |
| `Esc` 고치기 끝 | 있음(맨 위 하나 닫기) | `ui/app.slint:243-249` | 그대로 |
| `Space` 완료 | 있음 | `main.rs:1966` | 그대로 |
| `Ctrl+]` `Ctrl+[` 들여쓰기 | **없음. 하위 할 일 자체가 없다** | `crates/glasslet-todo-core/src/model.rs`에 parent 없음 | 모델부터(B.5). 한 키 길: `]` `[` |
| `Ctrl+Alt+Enter` 하위 항목 | 없음 | 위와 같음 | 추가. 한 키 길: `A` |
| `.` `v` 더보기 | 다름: `O`가 메뉴, `V`는 옮기기 모드 | `main.rs:1972,1952` | `.` = 메뉴(`O`도 유지). **`V`는 옮기기 모드로 둔다**(끌기의 대체, 기현님 지시). 구글과 다른 한 곳 |
| `Ctrl+↑↓` 옮기기 | 부분: `Alt+↑↓` | `ui/app.slint:268-269`, `main.rs:1950-1951` | `Ctrl+↑↓` 추가, `Alt+↑↓` 유지 |
| `Ctrl+Shift+↑↓` 맨 위·아래 | 부분: 메뉴에만 | `main.rs:1476-1477` | 추가. 한 키 길: 옮기기 모드 안에서 `Home` `End` |
| `s` 별 | 있음 | `main.rs:1968` | 그대로 |
| `+` `=` 별 붙이기, `-` 떼기 | 다름: `+`는 빠른 추가 | `ui/app.slint:286` | `+` `=` = 별 붙이기, `-` = 떼기. 빠른 추가는 `N` |
| `Home` `End` | 있음 | `main.rs:1920-1921` | 그대로 |
| `Ctrl+/` 단축키 | 없음(`F1`) | `ui/app.slint:253` | `Ctrl+/`와 `?` 추가 |
| `Ctrl+Z` | 있음 | `ui/app.slint:236,256` | 그대로 |
| `Ctrl+P` 인쇄 | 없음 | – | 안 함(`glasslet-cli todo ls`가 글로 낸다) |
| `!` 스팸 | 해당 없음 | – | 안 함 |

- TODO-DESIGN §10.1의 `R`(반복)·`P`(시간 잡기)·`F`(집중)·`Q`(작은 창)는 `fn key`에도 도움말 표에도 없다(`main.rs:1960-1973`, `pages.rs:11-34`). 문서에만 있다. 이번 계획의 범위 밖이지만 문서를 고칠 때 "미구현"으로 적는다.

### B.4 Todo 마우스

| 구글 Tasks | 지금 | 근거 | 계획 |
|---|---|---|---|
| T1 "할 일 추가" 줄 | 부분: 위의 빠른 추가칸 | `main.rs:1908-1910` | 그대로(자연어 해석이 더 낫다) |
| T2 제목 클릭 = 제자리 고치기 | **다름**: 클릭 = 고르기, 더블클릭 = 자세히 | `ui/parts.slint:285-296`(누름 288, 더블클릭 296) | **[결정 T1]** 제목 글자 클릭 = 제자리 고치기, 줄의 빈 곳 클릭 = 고르기 |
| T3 동그라미 = 완료 | 있음 | `main.rs:2000-2002` | 그대로 |
| T4 줄 위 버튼(별·메뉴) | 부분: 마감·별 | `ui/parts.slint:283`(`b-due`·`b-star`) | `⋯` 버튼 추가 |
| T5 끌어 순서·하위로 | **없음**. TODO-DESIGN §10.2는 약속했지만 `.slint`에 끌기 처리가 없다 | `ui/parts.slint:285-296` | 새로: 세로 끌기 = 순서, 오른쪽으로 24px 넘게 = 하위 |
| T6 다른 목록으로 끌기 | 없음 | 위와 같음 | 옆줄 목록 위에 놓기(목록이 빛남, §10.2의 원래 설계) |
| T7 날짜 칩 | 있음(DatePicker) | `main.rs:1969,2014` | 그대로 |
| T8 완료 묶음 | 있음 | `main.rs:1943-1949,2007-2010` | 그대로 |
| T9 목록 메뉴·정렬 | 부분: 이름·틴트·순서·비우기·지우기. 정렬 고르기는 미확인 | `main.rs:1452,1507-1535` | 정렬(내 순서 · 날짜 · 별 · 제목) 추가 |
| T10 옆줄 | 있음(보기 다섯 + 목록) | `main.rs:1911-1915` | "별표" 보기 추가 **[결정 T3]** |

### B.5 하위 할 일은 모델이 먼저다
- `glasslet-todo-core`의 `Task`에는 `note`·`star`·`order`는 있고 **parent가 없다**(`crates/glasslet-todo-core/src/model.rs:207,211,213`).
- Tasks 미러의 `GTask`에도 `parent`·`position`이 없다. 구글의 하위 할 일은 평평하게 들어온다(`crates/glasslet-todo-sync/src/gtasks/api.rs:25-62`).
- 그래서 순서는: ① core에 `parent: Option<Id>`(한 단계만, 구글과 같다) → ② 파일 형식·Drive 동기화 병합(TODO-SYNC-DESIGN) → ③ 계약(DAY-TODO-CONTRACT: Day가 보는 할일 마감은 하위도 줄로) → ④ 미러가 `parent`·`previous`로 `tasks.move` → ⑤ UI(들여쓰기, 끌기).
- 부모를 완료하면 하위도 완료(구글 동작). 부모를 지우면 하위도 휴지통.

---

## C. 키 바꾸기

원칙: **구글 키가 이긴다.** 밀려난 Glasslet 기능은 새 한 글자 키를 받는다. `V` `E` `[` `]` `Alt+화살표`는 끌기의 대체 길이라 그대로 둔다.

### C.1 Day 글자 자리표 (바꾼 뒤)

| 키 | 바꾸기 전 | 바꾼 뒤 |
|---|---|---|
| `A` | 목록 | 목록(일정표) |
| `B` | – | **캘린더 패널**(옛 `C`) |
| `C` | 캘린더 패널 | **새 일정**(구글) |
| `D` | 일 보기 | 일 보기 |
| `E` | 일정 시트 | 일정 시트 |
| `F` | – | 비움(전체 화면은 `F11`) |
| `G` | 날짜로 가기 | 날짜로 가기 |
| `H` | 공휴일 | 공휴일 |
| `I` | – | **할일 마감 보이기**(옛 `K`) |
| `J` | – | **다음 기간**(구글) |
| `K` | 할일 마감 | **이전 기간**(구글) |
| `L` | 음력 | 음력 |
| `M` | 월 보기 | 월 보기 |
| `N` | 빠른 추가 | **다음 기간**(구글) |
| `O` | `⋯` 메뉴 | `⋯` 메뉴 |
| `P` | – | **이전 기간**(구글) |
| `Q` | – | **빠른 추가 줄**(옛 `N`) |
| `R` | – | **새로 고침 = 지금 동기화**(구글) |
| `S` | – | **설정**(구글) |
| `T` | 오늘 | 오늘 |
| `U` | 되돌리기 | 되돌리기 |
| `V` | 옮기기 모드 | 옮기기 모드 |
| `W` | 주 보기 | 주 보기 |
| `X` | 4일 보기 | 4일 보기 |
| `Y` | – | 비움(연 보기 자리) |
| `Z` | (문서만) 격자 높이, 미구현 | **되돌리기**(구글) |
| `+` | 빠른 추가 | **캘린더 추가**(구글) |
| `-` `=` | – | **격자 높이** 줄이기·늘리기(옛 `Z` 계획) |
| `?` | – | **도움말** |
| `,` `.` `PgUp` `PgDn` | 이전·다음 | 그대로(Glasslet 덤) |
| `Backspace` | – | **휴지통**(`Delete`와 같음) |
| `F11` | – | **전체 화면** |

- 바뀌는 기능은 넷: 새 일정 `N`→`C`(빠른 추가 줄은 `Q`), 캘린더 패널 `C`→`B`, 할일 마감 `K`→`I`, 격자 높이 `Z`→`-` `=`.
- **[결정 D1]** `C`와 `Q`의 구분. 제안: `C` = 빠른 만들기 팝오버(M1과 같은 것. 제목 칸 + 날짜·시각 칩 + "더보기"), `Q` = 자연어 한 줄(지금의 빠른 추가). 입력이 가장 적은 길이 `Q`이므로 둘 다 남긴다.
- **[결정 D2]** `+`. 구글대로 "캘린더 추가"로 옮기면 제목 띠의 `+` 버튼(새 일정)과 키 `+`의 뜻이 갈린다. 제안: 구글대로 가고, 제목 띠 버튼의 풍선 도움말을 "새 일정 (C)"로 바꾼다.
- 입력칸에 포커스가 있으면 한 글자 키는 꺼진다(지금과 같음).

### C.2 Day에서 고칠 곳 전부
1. `crates/glasslet-day/src/main.rs` `fn key`(1337~): `"n"`(1442) → 다음, `"j"` 추가, `"k"`(1491) → 이전, `"p"` 추가, `"c"`(1471) → 새 일정, `"b"` = 패널, `"i"` = 할일 마감, `"q"` = 빠른 추가 줄, `"r"` = 동기화, `"s"` = 설정, `"z"` = 되돌리기, `"-"` `"="` = 격자 높이, `"?"` = 도움말, `"backspace"`.
2. `main.rs:2144,2147,2169,2172`: 버튼이 `key(&app, "c")`·`"g"`를 부른다. 패널 버튼은 `"b"`로.
3. `crates/glasslet-day/ui/app.slint:320`: `+` → `"cal-add"`. `Key.Backspace` → `"delete"`. `Key.F11` → `"fullscreen"`. `?` → `"help"`.
4. 도움말 표 `main.rs:1724-1747`(길이가 박힌 `[..; 22]` 배열): 아래 C.2.1대로. 줄 수가 바뀌므로 길이도 고친다. 표와 코드가 같아야 한다.
5. `crates/glasslet-day/src/strings.tsv`: 바뀐 도움말 글, 메뉴의 키 힌트("Paste (Ctrl+V)" 같은 것, `main.rs:1447`).
6. 캘린더 패널이 열렸을 때의 키(`main.rs:1361`)는 그대로.
7. DatePicker 안의 부품 키(`T` `M` `W` `0`)는 부품의 것이라 그대로.
8. `docs/DAY-DESIGN.md` §9 표 전체(1~5의 순서도 코드에 맞춘다: 지금 문서는 `M A W D`), §10(끌기를 1차로 올림), §4(빠른 추가 여는 키), §11(팝오버 둘 추가).
9. `docs/DAY-TODO-CONTRACT.md` §10.7: 공통 키 `N`(새로 만들기)은 **Day에서 빠진다**. "새로 만들기는 Day `C`·`Q`, Todo `N`"으로 고친다.
10. `docs/UI-CHECKLIST.md`·`docs/UX-GUIDELINES.md`에 `N`을 공통 키로 적은 곳이 있으면 같이.

#### C.2.1 Day 도움말 표(F1)와 DAY-DESIGN §9 표, 줄마다
| 지금 줄(`main.rs`) | 바꾼 뒤 |
|---|---|
| 1725 `1·D 2·W 3·M 4·X 5·A` | 그대로 (§9는 `M A W D`·`1~4`로 낡았다: 이 줄로 고친다) |
| 1726 `T` 오늘 | 그대로 |
| 1727 `, .  PgUp PgDn` 이전·다음 | `K P · J N` 이전 · 다음 기간 (`, .` `PgUp PgDn`도) |
| 1728 화살표 | 그대로 |
| 1729 `Enter` | 그대로 |
| 1730 `N  +` 빠른 추가 | `C` 새 일정 · `Q` 빠른 추가 줄 |
| 1731 `E · Ctrl+E` 시트 | 그대로 |
| 1732 `O · Menu key` | 그대로 |
| 1733 `V` 옮기기 모드 | 그대로 |
| 1734 `Alt+arrows` | 그대로 |
| 1735 `[  ]` | 그대로 |
| 1736 `Space` | 그대로 |
| 1737 `Delete` | `Delete · Backspace` |
| 1738 `U · Ctrl+Z · Ctrl+Y` | `Z · U · Ctrl+Z · Ctrl+Y` |
| 1739 `G` | 그대로 |
| 1740 `/` | 그대로 |
| 1741 `C · L · H · K` 캘린더·음력·공휴일·할일 마감 | `B · L · H · I` |
| 1742 `Ctrl+C · Ctrl+V` | 그대로 |
| 1743 `F1 · Ctrl+, · Alt+D` | `? · F1` 도움말, `S · Ctrl+,` 설정, `Alt+D` 밝기 |
| 1744 `Esc` | 그대로 |
| 1745 `Tab` | 그대로 |
| 1746 Quick add 보기 | 그대로 |
| (새 줄) | `R · F5` 지금 동기화 |
| (새 줄) | `+` 캘린더 추가 |
| (새 줄) | `- =` 격자 높이 |
| (새 줄) | `F11` 전체 화면 |
| (새 줄) | 마우스: 끌어 만들기 · 옮기기 · 길이 (끌기 없이는 `V` `E` `[ ]`) |
- §9에서 더 고칠 줄: `N +`(→ `C`·`Q`, `+`는 캘린더 추가), `C · L · H · K`(→ `B · L · H · I`), `Z` 격자 높이(→ `- =`), `U`(+`Z`), `Delete`(+`Backspace`), `F1`(+`?`), `Ctrl+,`(+`S`), 새 줄 `J N`/`K P`, `R`, `F11`.

### C.3 Todo 글자 자리표 (바뀌는 것만)

| 키 | 바꾸기 전 | 바꾼 뒤 |
|---|---|---|
| `Enter` | 자세히 | **제목 제자리 고치기**. 고치는 중에는 저장 + 아래에 새 줄 **[결정 T1]** |
| `E` | 제목 고치기 | **자세히 판**(Day의 `E` = 시트와 같아진다) |
| `F2` | 제목 고치기(지금은 `"e"`로 넘김, `ui/app.slint:264`) | 제목 제자리 고치기. `"e"`와 갈라 새 id `"rename"`으로 넘긴다 |
| `.` | – | `⋯` 메뉴(`O`와 같음) |
| `V` | 옮기기 모드 | 그대로(구글의 `v` = 메뉴와 다름. 의도한 차이) |
| `+` `=` | 빠른 추가 | **별 붙이기** |
| `-` | – | **별 떼기** |
| `[` `]` | 안 씀 | **내어쓰기 · 들여쓰기**(`Ctrl+[` `Ctrl+]`도) |
| `A` | – | **하위 할 일 추가**(`Ctrl+Alt+Enter`도) |
| `Ctrl+↑↓` | – | 한 칸 옮기기(`Alt+↑↓`와 같음) |
| `Ctrl+Shift+↑↓` | – | 맨 위 · 맨 아래 |
| `Ctrl+/` `?` | – | 도움말 |
| `F11` | – | 전체 화면 |
| `N` | 빠른 추가칸 | 그대로(Glasslet 덤. Tasks에는 `n`이 없다) |

- `S` `Space` `Home` `End` `Delete` `D` `B` `M` `G` `H` `O` `U` `1`~`5`는 그대로. Tasks와 부딪히지 않는다.
- `Ctrl+Shift+↑↓`·`Ctrl+Alt+Enter`는 세 키다. 고정 키로 되지만 한 키 길(`V` 안의 `Home` `End`, `A`)을 반드시 함께 둔다.
- 도움말 표 `src/pages.rs:12-34`(`KEYS`)에서 바뀌는 줄:
  - `N  +` 빠른 추가 → `N`
  - `Enter` Details → `Enter` 제목 고치기, 고치는 중에는 아래에 새 줄
  - `E  F2` Edit the title → `E` 자세히 · `F2` 제목 고치기
  - `Alt+↑ ↓` → `Alt+↑↓ · Ctrl+↑↓` 한 칸, `Ctrl+Shift+↑↓` 맨 위·아래
  - `V` → 그대로 + "안에서 `Home` `End` = 맨 위·아래"
  - `S` Star → `S` 별, `+ =` 붙이기, `-` 떼기
  - `O · Menu key` → `O · . · Menu key`
  - `F1 · Ctrl+, · Alt+D` → `? · Ctrl+/ · F1` 도움말, `Ctrl+,`, `Alt+D`
  - 새 줄: `] [` 들여쓰기·내어쓰기(`Ctrl+]` `Ctrl+[`), `A` 하위 할 일(`Ctrl+Alt+Enter`), `F11` 전체 화면, 마우스 끌기
- 고칠 곳: `crates/glasslet-todo/src/main.rs` `fn key`(1868~), `ui/app.slint:253-287`(키 넘기기), 도움말 표 `src/pages.rs:11-34`, 메뉴의 키 힌트(`main.rs:1385`), `src/strings.tsv`, `docs/TODO-DESIGN.md` §10.1·§10.2(끌기 미구현을 사실대로), §23.

---

### C.4 만든 것: Day 키·마우스 (2026-12-06, 6e06d23 키 · 03b3d44 day-core · 1394b1d 카드·끌기 · 9784080 도움말 · 971bf78 CLI)
- **키(C.1 그대로, 결정 D1·D2·D3):** J/N 다음, K/P 이전, C 빠른 만들기 카드, Q 자연어 줄, R 동기화, S 설정, Z(U) 되돌리기, ?/F1 도움말, Backspace·Delete 지우기, + 캘린더 더하기 팝업, B 캘린더 패널, I 할 일 마감 켜고 끄기, - = 시간 칸 높이(32~120px, 설정 `hourH`). F1 표(`HELP_KEYS`)는 시험 `help_keys_are_wired`가 `fn key`·app.slint와 맞춰 본다. DAY-DESIGN §9·§10·§11, 계약 §10.7 고침.
- **마우스:** 빈 곳 클릭 → 빠른 만들기 카드(30분, 종일 띠는 종일), 일정 클릭 → 자세히 카드(수정·지우기·⋯·×). 빈 곳 끌기 → 범위 만들기, 일정 끌기 → 옮기기, 아래 8px 끌기 → 길이, Esc → 취소. 끄는 동안 유령 상자(`Motion.press` 따라감, 놓으면 `Motion.move`), 원본은 0.35. 떨림 문턱 6px(Memo와 같음), 끌기 15분·키 30분. 월: 칩 끌어 날 옮기기, 빈 칸 끌어 여러 날 만들기, 날 숫자 → 일 보기, +N → 그날 목록. 종일 띠도 옮기기·만들기. V·E·[ ]·Alt+화살표는 그대로.
- 계산은 `glasslet-day-core::drag`(9 시험), 참석자는 `Event::attendees()` 읽기만(S-a). 카드는 `PopCard`·`CardButton`(glasslet-day `parts.slint`; 공용 glasslet-ui는 건드리지 않음, 나중에 옮길 후보). 색은 Look·틴트만.
- CLI: `glasslet-cli day ui KEY`(위 키 전부), `day ui card ID|new`. 앱 인자 `--key`·`--card`.
- **확인함(헤드리스 sway 1280×800, 빈 CONFIG·STATE·DATA·SECRETS, 로그인 안 함):** 위 클릭·끌기·Esc·Z 되돌리기·카드 저장(파일 생김)·Ctrl+E로 시트, 월·띠 끌기, + 팝업, C, ?, - =, CLI `day ui help`. 어둡게·밝게 둘 다. 스크린숏은 작업 보고에.
- **어긋남:** 월의 14px 칩도 누를 수 있게 함. 띠↔시간 칸 사이 끌기(M8) 없음 — 시각 일정을 띠로 끌면 시각을 지킨다. 할 일은 끌 수 없음. 가장자리 자동 스크롤 없음. 카드의 캘린더 칩은 캘린더가 둘 이상일 때만. 반복 일정 끌기는 이 회차만. 키로 연 팝업이 포커스 잃음에 닫힌 뒤 키가 죽던 옛 버그 고침(다시 포커스).
- **안 만듦:** 작은 월 옆 패널(M14), S-c(Suite 로그인 잇기), S3, S4, S6.
- **미확인:** 실화면(GNOME)·실제 손 떨림 문턱, 움직임은 정지 화면으로만, 움직임 줄이기, Windows, 실계정 동기화 뒤 끌어 옮긴 일정의 PATCH.
- **agy 검토 반영 (2026-12-06, 7b2f07d shell · 8f0f29b day-core·CLI · 3536c5e Day):** 24건 중 23건 진짜, #12(끌어 만들기 끝이 포인터 칸을 포함)는 설계대로라 시험으로 못박음. 근본 고침: 끌기는 시작한 곳(시간 칸/띠)에 머묾 `spot_like`, 다른 시간대 일정은 보이는 지역 시각의 변화를 저장 시각에 더함 `retime`(V도), 띠 자르기 `band_cols` 하나(view와 유령), 카드는 다시 그릴 때마다 `check_cards`(페이지·시트·V·사라진 일정), 두 번 클릭은 Slint가 새 항목에서 수를 다시 세므로 Day가 셈 `is_double`, 전체 화면 기록은 창 없는 `glasslet_shell::fullscreen::Track`(저장된 크기로 시작, 화면 크기는 보통 크기로 안 씀, 앱의 요청이 가는 중엔 뒤집지 않음) — CLI는 `window` 기능 없이 이것을 씀(지역 `on_off` 지움). `UI_KEYS`는 day-core 하나(CLI가 z·backspace 받음), `day ui`·`day fullscreen`은 `--config-dir`을 앱에 넘김. 빠른 카드 저장 실패는 카드를 두고 알림.
- **확인함(헤드리스 sway 1000×760, 빈 CONFIG, 로그인 안 함, 어둡게·밝게):** 일정 두 번 클릭→시트, 뉴욕 일정 15:00 표시·카드·2시간 위로 끌기→저장 23:00(뉴욕), 띠 여러 날 시각 일정 끌기 유령, 띠 위로 끌어 만들기→카드, 짧은 일정 아래 가장자리 오른쪽 클릭 메뉴, C 뒤 바로 친 "meeting" 다 들어감·카드 뒤 Backspace 안 지움, 카드→S→Esc 한 번에 페이지 나감, + 팝업이 패널 안, 시트에서 F11 들어가고 나옴, CLI `--config-dir day ui +`가 시험 창에.
- **agy 뒤 미확인:** Qt 상태가 30ms보다 늦을 때(6b·c)·창 관리자 전체 화면 직후 저장, 줌 아웃 스크롤 고정(#18), 끄는 중 휠(#13), 띠의 할 일(#8), 포커스 잃은 뒤 시트 키(#10, wtype마다 포커스가 나가 헤드리스로 못 봄), 움직임 줄이기, Windows·GNOME. Todo는 같은 `native::Fullscreen`을 써서 뒤집힘·화면 크기 저장 고침을 받지만, 시작 때 `seed`와 400ms 두 번째 확인은 Todo에 안 넣음(Todo 파일은 이번 일에서 손대지 않음).

### C.5 만든 것: Todo 키·마우스·하위 할 일·Tasks 동기화 (2026-12-06)
커밋: 28319d5 core 하위 할 일·정렬·별표 보기 · 808ddd1 끌기 계산 · 2ba3c7a 앱 키·마우스 · adbb28a CLI · aa50262 c95747a 5f5651d 525703a e09aaca Tasks 미러(아래 D.2).
- **모델(B.5 ①②):** `Task.parent`(없으면 파일에 키 없음 → 옛 파일·옛 Glasslet과 바이트가 같다, 옛 Glasslet은 `extra`로 지킨다). 한 단계, 같은 목록. `order`는 형제끼리. 부모 완료·휴지통·목록 옮기기 = 하위도 함께(구글). Drive 병합은 칸별이라 `parent`도 칸별(시험). `glasslet-todo-core/src/tree.rs`: `set_parent`·`indent`·`outdent`·`move_step`·`tree`·`Sort`·`drop_target`.
- **키(C.3 그대로):** `Enter`·`F2`·제목 클릭 = 줄에서 제목 고치기, 고치는 중 `Enter` = 저장 + 아래 새 줄(빈 줄에서 Enter·Esc = 닫기), `↑↓` = 저장하고 옆 줄 고치기. `E` 자세히. `]` `[`(`Ctrl+]`, `Ctrl+[`는 Esc+Ctrl로 받음) · `A`(`Ctrl+Alt+Enter`) · `+` `=` `-` · `.` · `?` `Ctrl+/` · `Ctrl+↑↓` · `Ctrl+Shift+↑↓`(V 안의 `Home` `End`도) · `6` = 별표 보기. `N` 빠른 추가는 그대로. 도움말 표 `pages.rs` `KEYS`, TODO-DESIGN §10.1·§10.1.1.
- **마우스(B.4):** T2 제목 클릭 = 제자리 고치기(빈 곳 = 고르기, 더블클릭 = 자세히). T5 줄 끌기 = 순서 / 오른쪽 24px = 하위 / 왼쪽 24px = 위 단계, 6px 떨림 문턱(Memo와 같다), 놓일 자리 선(`Motion.hover`), 끌리는 줄은 포인터를 바로 따름, 놓으면 `Motion.move`. T9 목록 메뉴 "정렬…": 내 순서 · 날짜 · 별표 먼저 · 최근 추가(`view.json`, 이 PC만). 내 순서가 아니면 옮기기·들여쓰기·끌기를 토스트로 막는다(구글과 같다). T10 옆줄 "별표"(결정 T3). 줄 메뉴에 자세히(E)·제목 고치기(Enter)·하위 할 일 추가(A)·하위로(])/빼기([).
- **움직임(E.5.1):** 들여쓰기·내어쓰기 줄의 x `Motion.move`, 순서 바뀜 y `Motion.move`(원래), 제자리 고치기 칸 `Motion.pop`, 끌기 선 `Motion.hover`, 별 `Motion.press`(커지며 나타남). 색은 모두 `Look`(끌리는 줄 `Look.glass-top`+강조색).
- **CLI:** `todo add --parent`, `todo indent|outdent`, `todo move ID --up|--down|--top|--bottom|--before|--after [--parent|--no-parent]`, `todo star|unstar`, `todo ls --sort mine|date|starred|recent`·`--view starred`(하위는 들여서), `--json`에 `parent`, `todo sync tasks import`.
- **Tasks 미러(D.2):** S11 `parent`·`position` 양방향(`tasks.move` parent/previous), S10 처음 켤 때 구글 목록·할 일·하위·순서 가져오기, S9 Drive 동기화 없이 미러만, S8/S-b 로그인하면 미러 기본 켬 + Todo 첫 동의에 tasks 범위. 가짜 서버 시험만.
- **확인함:** `cargo test` todo-core 101 · todo-sync 91 · todo 8 · cli 23 통과. 릴리스 빌드(새 의존성 없음, `glasslet-todo` 16.77 → 17.02 MB). 헤드리스 sway(Qt, 빈 CONFIG·STATE·DATA·SECRETS, 로그인 안 함): 트리 그리기, `Enter`→고치기→`Enter`→새 줄→`Enter`, `A`로 하위 둘, `[` `]` `+` `=` `-` `Ctrl+↓` `Ctrl+Shift+↑` `U`(되돌리기), `.` 메뉴, `?` 도움말, `E` 자세히, `6` 별표 보기, 정렬 메뉴 → 최근 추가(`view.json`), 끌기 셋(하위들 사이로 넣기 · 왼쪽으로 빼며 위로 · 오른쪽으로 하위), 떨림 안의 클릭 = 제목 고치기. 어둡게·밝게.
- **미확인:** 실계정 Tasks(S14 전부), GNOME 실화면, 움직임은 정지 화면으로만, 움직임 줄이기 켬, Windows. 헤드리스에서 `wtype`가 끝날 때 키보드가 떠나면 고치던 칸이 250ms 뒤 저장하고 닫힌다(실사용에서는 창이 포커스를 잃을 때와 같음).
- **계획과 다른 곳:** T6(옆줄 목록 위에 놓기)·끌기 가장자리 자동 스크롤은 안 했다(`M`·메뉴·`V`로). 끌기는 목록 보기에서만(전체 보기는 키로). 날짜·별표 보기의 하위는 평평하게. 구글 Tasks 미러: 같은 이름 목록은 묻지 않고 합친다, 같은 할 일은 합치지 않는다, 로컬 기본 목록은 "내 할 일"과 짝짓지 않는다(기본 목록이 없는 새 PC는 예외, 아래 agy 검토 반영), ~~Memo·설정·CLI 로그인은 tasks 범위를 싣지 않는다~~(ffe0c38부터 싣는다). 합칠지 묻는 창(`Report.lists_taken`)은 아직 없다. 도움말 표 ↔ `fn key` 자동 대조 시험(G.2)은 없다(키는 `.slint`에서 이름으로 바뀐다).
- **agy 검토 반영 (2026-12-06, 25건 중 24건 고침):** a1030d6 core — 형제끼리만 번호 다시(#10), 살아 있는 부모 영구 삭제 = 하위도 영구 + purged.json(#9), 끝난 부모엔 하위 못 붙임·하위를 다시 열면 부모도 열림(#13, Glasslet의 규칙: 구글 Tasks가 그렇게 하는지는 미확인; 미러에서는 구글에 부모 열림이 다음 회차에 간다), 최근 추가 = 시각 비교(#18). cfc8da0 미러 — 구글이 지운 부모의 하위는 구글도 지웠고 여기서 안 바뀐 것만 함께 휴지통, 나머지는 위 단계로 남김(#1), 앞 형제가 빠져도 내 옮김으로 읽지 않음(#2), 하위 있는 줄을 하위로 보낼 때 그 하위를 먼저 위 단계로(#3), 새 항목이 보이면 목록 통째로 다시 읽기(#4), 가져온 목록 id = 구글 목록 id에서 만든 값·기본 목록 없는 새 PC는 구글 첫 목록이 기본 목록(#5). 58250a3 앱 — 하위까지 되돌리기·옮기기 되돌리면 부모 밑 제자리(#8), 줄 칸에 친 글을 앱이 들고 있다가 다른 줄·보기·검색·페이지·끝내기·Esc 어디서든 저장(#6 #7), 미러만 켠 때 미러 결과로 동기화 상태(#12), 이름 바꾸기 칸 자리(#14), 못 옮기는 곳은 줄을 들지 않음·취소 때 누름 끝(#15 #22), 끌리는 줄 밝은 모양(#16), 놓일 선이 하위 아래(#17), 여럿 들여·내어쓰기(#20), 칸에 칠 때 F2·Ctrl+Esc 막음(#21), 고치는 칸 아래 둘째 줄·끝 단추 숨김(#23), 정렬된 목록에서 V·맨 위/아래 막음(#24), 줄 너비·끌기 뒤 y `Motion.move`(#25). 22ff574 CLI(#19). ffe0c38 Suite 로그인(Memo·설정·CLI 포함)이 tasks 범위도 묻는다 — 위 "CLI 로그인은 tasks 범위를 싣지 않는다"는 이제 아니다(Day는 따로 로그인, 캘린더 범위 안 넣음). **확인함:** `cargo test` todo-core 106 · todo-sync 96(새 미러 시험 5개는 고치기 전 코드에서 실패 확인) · todo 10 · cli 23 · drive. 릴리스 `glasslet-todo` 17.08 MB. 헤드리스 sway(빈 CONFIG·STATE·DATA·SECRETS, 로그인 안 함, 어둡게·밝게): 줄 칸에 친 글이 보기 바꿈·다른 줄 클릭에 저장(`flush`), 고치는 칸 밑 둘째 줄 숨음, 날짜 보기에서 줄이 안 들림, 부모 삭제 → `U`로 하위까지 돌아옴, 밝은 모양의 끌리는 줄, 하위들 사이 왼쪽 끌기 = 선과 떨어지는 곳이 부모 묶음 아래. **안 고침:** #11 전체 화면 크기 기억은 `glasslet-shell` `Fullscreen` 몫(이 작업 범위 밖). **미확인:** 실계정 Tasks에서 #1–#5(가짜 서버만; 구글이 새 항목에 형제 position을 stamp 없이 바꾸는지는 가짜의 가정), #12는 빌드만(네트워크 실패 재현 없음, 시험 없음), 헤드리스로 못 돌린 것: #7 검색에서 새 줄·Esc로 끝내기, #20 #21 #22 #24(각 확인은 한 모양에서만), #14는 넓은 창 옆줄을 못 봄(헤드리스 창이 좁아 칩만), #25 움직임은 정지 화면으로 못 봄, 실계정 로그인 동의 화면.

## D. 동기화: 지금과 빈 곳

### D.1 Day ↔ Google Calendar
이 절의 줄 번호는 조사 에이전트가 읽은 것이다. "직접 확인"이라 적은 곳만 내가 다시 봤다. 구현 전에 그 줄을 다시 연다.

있는 것.
- 양방향 엔진. 받기는 `syncToken` + `showDeleted`(`crates/glasslet-day-sync/src/google.rs:347-350`), 만료되면 전체 다시(`remote.rs:42`). 보내기는 만들기·PATCH·지우기에 etag `If-Match`(`google.rs:430-452`). 둘 다 바뀌면 서버 것이 자리에, 내 것은 충돌 사본(`engine.rs:146,209`).
- 맞춰 옮기는 것: 제목·장소·설명, 종일/시각+시간대(`google.rs:283-290`), RRULE·EXDATE·RDATE, 바뀐·취소된 회차(`:229-257`), 알림(팝업), 캘린더 색 → 가까운 틴트(`:342`).
- **내장 클라이언트를 쓴다.** `oauth::load_client`가 파일 → 내장 순(`crates/glasslet-google/src/oauth.rs:39-43`), Day는 `has_client`로 본다(`crates/glasslet-day/src/sync.rs:261`).
- 도는 때: 시작, 쓴 뒤 3초, 5분마다, "지금 동기화", CLI `day sync`(`crates/glasslet-day/src/sync.rs:1-21,160`).

빈 곳.
| # | 빈 곳 | 근거 | 할 일 |
|---|---|---|---|
| S1 | **로그인이 둘이다**(브라우저 동의 두 번). Day는 자기 토큰(`glasslet-day`/`google-<id>`), Suite는 `glasslet`/`google-drive`. 동기화를 막지는 않는다 | `glasslet-day-sync/src/account.rs:10`, `glasslet-drive/src/account.rs:11-12` | **[결정 S-c]** ㉮ 그대로(Day는 구글 계정 여러 개 + CalDAV, 지금 모델) / ㉯ Suite 로그인 하나로 합침(`drive::account::sign_in(extra = 캘린더 범위)`, 토큰은 `token_source` `account.rs:255`; 대신 Day의 여러 구글 계정을 잃는다) / ㉰ **제안**: Suite에 로그인돼 있으면 Day의 "구글 추가"가 그 계정을 한 번의 동의로 잇고, 다른 계정 추가는 지금 길로 남긴다 |
| S2 | 도움말이 아직 "클라이언트 파일을 직접 만들라"고 한다 | `crates/glasslet-day/src/main.rs:1749-1759`, `sync.rs:283`, `docs/DAY-DESIGN.md:469,477-478` | **했음 9784080**: 도움말·토스트·DAY-DESIGN §31.6이 "설정 › Google, 브라우저 로그인만" (Memo·Todo의 같은 토스트는 이 일 밖이라 남김) |
| S3 | 포커스 받을 때 동기화가 없다(Todo는 있다) | `glasslet-day/src/sync.rs:1-5` | Todo와 같은 규칙(마지막 시도 뒤 30초). **아직 안 함** |
| S4 | 참석자·일정별 색(`colorId`)을 안 옮긴다 | `google.rs`에 없음 | 색은 옮긴다(틴트로). 참석자는 읽기만(지우지 않게 `X-`로 실어 둠) **[결정 S-a]** |
| S5 | 캘린더 고르기·원격 캘린더 만들기가 없다. 전부 자동 연결 | `engine.rs:51-63`, `remote.rs:74-81` | 캘린더 패널에서 켜고 끄기는 있음. 원격 만들기는 범위가 `calendar`로 넓어져야 해서 안 함 |
| S6 | `day sync --dry-run`이 문서에만 있다 | `glasslet-cli/src/day.rs:1090` | 만든다(실계정 첫 시험에 필요). **아직 안 함** |
| S7 | **실계정으로 돌린 적이 없다** | 시험은 가짜 Transport(`google.rs:558-640`), `DAY-DESIGN.md:444` | G.4의 실계정 절차. 기현님 허가 뒤 |

### D.2 Todo ↔ Google Tasks
있는 것.
- Tasks 미러: 양방향, 칸마다 3-way, 충돌은 Glasslet이 이기고 구글 값은 `trash/conflicts/`(`crates/glasslet-todo-sync/src/gtasks/mirror.rs:12-14`).
- 범위는 나중에 더한다: 미러를 켤 때 `account::sign_in(.., &[SCOPE], ..)`로 **합집합을 다시 동의**(`gtasks/service.rs:171-178`, `glasslet-google/src/oauth.rs:189`의 `prompt=consent`). `include_granted_scopes`는 안 쓰고 `Config.scopes`로 합친다. 구글이 안 준 범위는 기록에서 뺀다(`glasslet-drive/src/account.rs:172-180`).
- 범위가 없으면: 켤 때 브라우저 동의를 다시 띄우고(`glasslet-todo/src/sync.rs:587-604`), 도는 중이면 미러를 끄고 알린다(`gtasks/service.rs:139-142`).

빈 곳.
| # | 빈 곳 | 근거 | 할 일 |
|---|---|---|---|
| S8 | **미러는 기본이 꺼짐.** Drive의 Todo 동기화(`todo`)도 기본 꺼짐 | `glasslet-drive/src/account.rs:76-77`(직접 확인) | **[결정 S-b]** 로그인 화면에서 "Google Tasks와 맞추기"를 기본 켬으로 묻고, 첫 로그인 때 tasks 범위를 한 번에 청한다 |
| S9 | 미러는 Drive 한 판이 깨끗이 끝난 뒤에만 돈다 | `glasslet-todo-sync/src/service.rs:105,130-131`(`mirror_may_run`, 직접 확인) | 미러만 켠 사람도 돌게: Drive 판이 꺼져 있으면 미러만 돈다 |
| S10 | **이미 있는 구글 목록을 가져오지 않는다.** 같은 이름의 목록을 새로 만든다 | `docs/TODO-SYNC-DESIGN.md:210,321` | "구글 Tasks와 양방향"이라 부르려면 필수: 처음 켤 때 구글 목록·할 일을 가져와 짝짓는다(이름이 같으면 합칠지 묻기) |
| S11 | 하위 할 일·순서를 안 옮긴다(`parent`·`position` 없음) | `gtasks/api.rs:25-62` | B.5 뒤에 `tasks.move(parent, previous)` |
| S12 | 마감은 날짜만 | Tasks API가 시각을 주지 않는다 | API의 한계. 시각은 Glasslet에만 남는다(문서에 적는다) |
| S13 | 별·태그·알림·반복 규칙은 안 간다 | API에 칸이 없다(별 포함) | 한계로 적는다. 반복은 열린 회차만(지금대로) |
| S14 | 실계정 미확인: 한도, etag, `completed:null`, 반복 할 일의 모양 | `docs/TODO-SYNC-DESIGN.md:330` | G.4 |

### D.3 "양방향 동기화"라고 부르기 위한 최소
- Day: S2·S7. 엔진은 이미 양방향이다. (S3·S4·S6은 같이 하면 좋다. S1은 편의의 문제라 결정에 따른다.)
- Todo: S8·S9·S10·S14. S11은 하위 할 일(B.5)과 같이.

### D.4 기현님이 Cloud 콘솔에서 할 일 (내가 하지 않는다)
`docs/GOOGLE-SIGN-IN.md:25-31` 기준: 동의 화면은 2026-12-06 **프로덕션 게시, 미인증**(경고 화면, 100명 한도). 범위 목록에 `drive.appdata`·`calendar`·`tasks`가 적혀 있다.
1. 내장 클라이언트의 프로젝트에서 **Google Calendar API**와 **Google Tasks API**를 "사용"으로(API 및 서비스 → 라이브러리). 지금 켜져 있는지는 미확인. 꺼져 있으면 첫 호출이 403 `accessNotConfigured`.
2. 동의 화면(데이터 액세스)의 범위에 코드가 청하는 것이 다 있는지 본다: `drive.appdata`, `calendar.events`, `calendar.calendarlist.readonly`(`google.rs:20`), `tasks`. 넓은 `calendar` 하나로 적혀 있으면 좁은 둘로 바꾸는 편이 낫다.
3. 인증 심사: `calendar.*`·`tasks`는 민감 범위다(`GOOGLE-SIGN-IN.md:26`). **미인증으로도 쓸 수 있다**(경고 화면에서 "고급 → 이동", 100명 한도). 범위를 더해도 기현님 혼자 쓰는 동안은 심사를 낼 필요가 없다. 경고를 없애거나 100명을 넘기려면 심사(홈페이지·개인정보처리방침·시연 영상)가 든다. 정확한 조건은 콘솔 화면에서 다시 확인(이번에 구글 정책 쪽은 읽지 않았다).
4. S-b·S-c에서 범위가 늘면 첫 실행에서 브라우저 동의를 한 번 다시 한다.

---

## E. 전체 화면 (`glasslet_shell::native`)

### E.1 바탕
- Slint에 `Window::set_fullscreen(bool)`·`is_fullscreen()`이 있다. Qt 백엔드는 Qt 창 상태와 맞춘다(`vendor/slint/i-slint-backend-qt/qt_window.rs:2679-2684`: 창 관리자가 바꿔도 `is_fullscreen`이 따라온다). winit 쪽이 어떤 전체 화면(테두리 없는 것 / 독점)을 쓰는지는 **미확인**: 1번 일에서 vendor의 winit 백엔드를 읽고 적는다.
- (계획 당시) 저장소에 전체 화면 코드가 없었다. 만든 것은 E.9.
- 두 앱의 창은 `no-frame` + 투명 배경 + `resize-border-width: 6px`(`crates/glasslet-day/ui/app.slint:40-42`, `crates/glasslet-todo/ui/app.slint:20`).

### E.2 API (`crates/glasslet-shell/src/native.rs`에 추가)
```rust
/// 전체 화면 상태와, 들어가기 전의 보통 창 자리.
pub struct Fullscreen { normal: Cell<Option<((u32, u32), Option<(i32, i32)>)>> }
impl Fullscreen {
    pub fn is_on(&self, w: &slint::Window) -> bool;            // w.is_fullscreen()
    pub fn set(&self, w: &slint::Window, on: bool);            // 켤 때 window::geometry를 normal에 담는다
    pub fn toggle(&self, w: &slint::Window) -> bool;
    /// 저장할 자리: 전체 화면이면 들어가기 전 것, 아니면 지금 것.
    pub fn normal_geometry(&self, w: &slint::Window) -> ((u32, u32), Option<(i32, i32)>);
    /// 창 관리자가 바꾼 것(sway `fullscreen toggle` 등)을 따라간다. 바뀌었으면 Some(새 상태).
    pub fn sync(&self, w: &slint::Window) -> Option<bool>;
}
```
- `sync`는 `native::on_event`의 `Event::Resized`(`native.rs:15-24`, 두 백엔드 공용)에서 부른다. Qt에서 전체 화면 바뀜이 `Resized`로 오는지는 1번 일에서 확인하고, 안 오면 `Event::Fullscreen(bool)`을 더한다. 앱은 돌아온 값으로 `.slint`의 `fullscreen` 속성을 맞춘다.
- 백엔드 갈림은 이 안에만. 앱 crate에는 `cfg`가 없다.

### E.3 보통 자리로 저장하지 않기
- Day `remember_geometry`(`crates/glasslet-day/src/main.rs:2070-2077`)와 Todo `remember_window`(`crates/glasslet-todo/src/main.rs:2245-2252`)가 `window::geometry`를 그대로 저장한다. **`Fullscreen::normal_geometry`로 바꾼다.** 안 그러면 다음에 모니터 크기의 보통 창으로 뜬다. Todo는 시작 때 저장된 크기를 `set_size`로 넣는다(`main.rs:2583-2586`): 이 값이 전체 화면 크기가 되면 안 된다. `window::geometry`를 부르는 곳은 Calc(`glasslet-calc/src/main.rs:2541`)·Clock·Memo에도 있지만 이번 범위는 Day·Todo뿐이다(같은 API라 나중에 그대로 쓴다).
- 상태 파일에 `fullscreen: bool`을 따로 저장한다. 다음 시작: 보통 자리에 먼저 놓고(`window::restore_place`, `window.rs:267`. 보이기 전 자리 잡기 c70d7dd의 길 그대로) 보인 뒤에 전체 화면으로. **[결정 F1]** 전체 화면으로 닫았으면 전체 화면으로 다시 여는가. 제안: 그렇다.
- `Mover`의 끌기 자리(`drag.rs`)·`size_limits`(`window.rs:187`)는 전체 화면 동안 건드리지 않는다.

### E.4 전체 화면에서 글래스 틀
| 부분 | 보통 창 | 전체 화면 |
|---|---|---|
| 모서리 반지름 | 둥글다 | 0 (둥글면 모서리로 바탕 화면이 보인다) |
| 바깥 테두리·빛 띠 | 있다 | 없다(안쪽 글래스 판만) |
| `resize-border-width` | 6px | 0 |
| 제목 띠·빈 글래스 끌기(`MoveHandle`, `glasslet-ui/ui/shell.slint:253`) | 창 이동 | 꺼짐(`enabled: !fullscreen`). `press-down`의 팝업 닫기는 남긴다 |
| 제목 띠 더블클릭 | 없음 | 두 상태 모두 전체 화면 토글 **[결정 F2]** |
| 핀(항상 위) | 켬/끔 | 그대로 둔다(나오면 원래대로) |
| 글래스 불투명도 | 사용자 값 | 사용자 값 그대로(투명 창이라 뒤가 비친다. FemtoVG·Qt 모두 알파 유지) |
| 버튼 | `⛶` 꼴 "전체 화면 (F11)" | "전체 화면 끝내기 (F11)". 자리는 핀과 `–` 사이 |

- 창 속성 `in property <bool> fullscreen`을 두 앱의 창에 둔다. 창 틀을 그리는 곳(공용 `GlassPanel`, `glasslet-ui/ui/shell.slint:383`으로 보이나 **어느 사각형이 바깥 틀인지는 구현 때 확인**)의 반지름·테두리가 이 속성을 따르게 한다. 틀 로직은 `glasslet-ui`에 한 번만.
- `Esc`는 전체 화면을 끝내지 않는다. Esc는 "맨 위 하나 닫기"만(UX §1). 나가는 길은 `F11`·버튼·≡ 메뉴·CLI.

### E.5 움직임
- 창 크기 바뀜 자체는 창 관리자가 한다. 우리가 프레임마다 크기를 바꾸며 흉내 내지 않는다(Wayland에서 불가, X11에서 끊긴다).
- 창 **안**을 부드럽게 한다. 토큰만 쓴다(`glasslet-ui/ui/base.slint:111-120`).
  1. 들어갈 때: 반지름·테두리 → 0 (`Motion.press`), 그 뒤 `set_fullscreen(true)`.
  2. 크기가 바뀐 첫 프레임에 내용 판 `opacity` 0.6 → 1 (`Motion.calm`), 배치 바뀜(옆 패널 나옴, 격자 넓어짐)은 `Motion.move`.
  3. 나올 때: `set_fullscreen(false)` → 반지름·테두리가 돌아옴(`Motion.move`).
- 움직임 줄이기 설정이면 토큰이 0ms라 바로 바뀐다.

### E.5.1 새 동작마다의 움직임 (이 문서 전체, 토큰만)
| 동작 | 토큰 |
|---|---|
| 빠른 만들기·자세히 팝오버 열기/닫기 | `Motion.pop`(불투명도 + 살짝 커짐) |
| 끄는 동안의 유령 블록·끌리는 일정 | 포인터를 바로 따름(움직임 없음), 맞춤 칸 표시는 `Motion.press` |
| 놓은 뒤 제자리로 들어가기 · 취소되어 돌아가기 | `Motion.move` |
| 길이 바꾸기 손잡이 나타남, 줄 위 버튼 | `Motion.hover` |
| 기간 넘기기(`J` `K`), 보기 바꾸기 | 지금의 것 그대로(DAY-DESIGN §12) |
| Todo 제자리 고치기 열림(줄이 커지며 세부 칸) | `Motion.move` |
| Todo 들여쓰기·내어쓰기, 순서 바뀜, 끌어 놓기 | `Motion.move`(줄의 x·y) |
| 끌기 중 놓일 자리 선 · 목록이 빛남 | `Motion.hover` |
| 별 붙이기·떼기 | `Motion.press` |
| 전체 화면 | E.5 |

### E.6 Day의 좁은 모드와
- 좁은 모드는 `compact: root.width < 520px`(`crates/glasslet-day/ui/app.slint:63-65`), Rust는 `on_compact_changed`(`main.rs:2467`)로 받는다.
- 전체 화면은 넓으므로 저절로 보통 배치가 된다. 따로 갈림을 만들지 않는다.
- 오늘판(좁은 창)에서 `F11`: `compact`가 false로 바뀌며 `settings.view`의 보기가 나온다. 이 바뀜에 교차 페이드(`Motion.calm`). 고른 날·고른 일정은 그대로여야 한다(시험 항목).
- 전체 화면에서는 옆 패널(M14)을 기본으로 편다. 넓이 900px 이상의 보통 창도 같다.
- **좁은 창의 1일·4일 보기**(기현님, 2026-12-08): 520 px 미만에서도 1일과 4일 시간표는 그대로 보인다. 주와 월만 오늘판으로 바뀐다(`view::grid_on`·`list_on`, Slint `compact-grid`·`compact-list`). 보기 줄에는 일·4일·목록 칩이 남고, 기간 제목은 제목 막대로 올라가 ‹ 오늘 › 줄에 칩 자리를 낸다. 가장 좁은 340 px에서도 칩이 잘리지 않게 줄 간격을 3 px로 줄였다.
- Todo도 같다: 좁은 배치(`NarrowChip`, `crates/glasslet-todo/ui/parts.slint:164`)에서 들어가면 옆줄이 있는 넓은 배치로.

### E.7 여는 길 (모든 기능에 CLI)
- 키 `F11`(두 앱의 `key-pressed`에 `Key.F11` → `"fullscreen"`). 한 키다.
- 제목 띠 버튼, ≡ 메뉴 "전체 화면".
- IPC: `{"v":1,"cmd":"fullscreen","on":true|false|null}`(null = 토글). 받는 곳 `crates/glasslet-day/src/main.rs:1945`, `crates/glasslet-todo/src/main.rs:2084`.
- CLI: `glasslet-cli day fullscreen [on|off]`, `glasslet-cli todo fullscreen [on|off]`. 앱 인자 `--fullscreen`.

### E.8 플랫폼별 확인할 것
- Linux Qt(주 길): GNOME Wayland, 헤드리스 sway(출력 하나를 채우는지 `grim`으로).
- Windows winit: 투명 + 테두리 없는 전체 화면에서 깜빡임·작업 표시줄. **미확인으로 시작**, 기현님이 Windows 빌드를 청할 때 본다.
- 렌더러 대체 잠금 버그(window-restore 메모)는 이 일과 따로다.

### E.9 만든 것 (2026-12-06, G.1 1번 일)
- `glasslet_shell::native::Fullscreen`(`set`·`toggle`·`is_on`·`normal_geometry`·`sync`)과 `on_off`, 순수 함수 `pick_normal` + 단위 시험. 백엔드 갈림 없음: Slint `set_fullscreen`을 Qt는 창 상태로, winit(1.19.1)은 `Fullscreen::Borderless(None)`로 한다(독점 아님). 두 백엔드 모두 창 관리자의 바뀜을 `is_fullscreen`에 돌려준다.
- **Qt는 크기 바뀜(`Resized`)을 창 상태 바뀜보다 먼저 보낸다**(헤드리스 sway에서 확인). 그래서 `Event::Fullscreen`을 더하지 않고, 앱이 `Resized`·`Moved` 뒤 30ms에 `sync`를 부른다.
- 공용 `GlassPanel`: `fullscreen` 속성(반지름 22→0, 테두리 1→0, 들어갈 때 `Motion.press`, 나올 때 `Motion.move`), 네모가 된 뒤 `flattened` → 앱의 `fullscreen-go`가 창을 전체 화면으로. 크기 바뀐 첫 프레임에 `veil` 0.6 → 1(`Motion.calm`, 앱이 `keys`에 `opacity: glass.veil`). `MoveHandle.fixed`: 전체 화면에서 끌기 없음, 누르면 팝업 닫기는 그대로. 아이콘 `Icons.fullscreen`·`fullscreen-exit`(Material).
- Day·Todo: `F11`(`header("fullscreen")`, `fn key` 표는 건드리지 않음), 제목 띠 버튼(핀과 `–` 사이, 툴팁 "전체 화면 (F11)"/"전체 화면 끝내기 (F11)", 켜지면 lit), ≡ 메뉴 "전체 화면", 제목 띠 더블클릭(F2), `resize-border-width` 0, IPC `{"cmd":"fullscreen","on":true|false|null}`, 앱 인자 `--fullscreen [on|off|toggle]`(맨 `--fullscreen` = 켬), CLI `glasslet-cli day|todo fullscreen [on|off]`(말 없으면 뒤집기).
- 저장: `window.json`의 w·h·x·y는 늘 보통 창의 것, `"fullscreen": true`를 따로. 다음 시작에 보통 자리에 놓고 보인 뒤(30ms 타이머) 전체 화면(F1).
- **확인함(헤드리스 sway 1280×800, Qt, 빈 CONFIG·STATE·DATA·SECRETS 폴더):** Day·Todo 모두 F11 → 출력 전체(1280×800)를 채우고 모서리 픽셀이 글래스 색(각짐), 다시 F11/CLI `off` → 760×560 둥근 창; 전체 화면에서 닫기 → `window.json` w 760·h 560·`fullscreen:true` → 다시 켜면 전체 화면; 제목 띠 더블클릭 → 전체 화면; `swaymsg fullscreen toggle` 들어가기·나오기를 버튼·틀이 따라감, 그 상태로 닫아도 보통 크기 저장; 좁은 Day(420px, 오늘판)에서 F11 → 월 보기, 나오면 오늘판. 어둡게·밝게 둘 다. Windows `cargo check --target x86_64-pc-windows-gnu` 통과.
- **미확인:** GNOME Wayland 실화면, X11·rootful Xwayland에서 나온 뒤 자리(Wayland는 자리를 모른다), 움직임(반지름·veil 페이드)은 정지 화면으로만 봤다, 움직임 줄이기 켬, 고른 날·일정이 유지되는지(눈으로만), Windows 실행(깜빡임·작업 표시줄), Calc·Clock·Memo의 `GlassPanel` 반지름 애니메이션(빌드만 확인, 그 앱들은 `border-radius`를 덮어쓴다).

### E.10 agy 2차 검토 반영·첫 연결 안전 (2026-12-06)
- 11건 모두 실제 문제였다. 미러 #1–#4 `376e26d`·`f8f5cea`, Todo #7–#9 `8793bc7`, 셸 전체 화면·첫 실행 seed #10·#11 `71e6d50`, 로그인·범위·계정 #5·#6 `1d44378`. #3: 같은 구글 목록에 묶인 Glasslet 목록이 둘이면 기본 목록, 아니면 작은 id 하나만 남는다. 진 쪽은 구글에 새 목록이 생긴다(구글에 "Work"가 둘 보일 수 있다). **2026-12-07 바뀜(기현님 "하나로 합쳐"):** 같은 이름 목록은 하나로 접는다(할 일은 남는 목록으로 옮기고, 진 목록은 휴지통). 구글에는 "Work" 하나. TODO-SYNC-DESIGN §12.1.
- 첫 연결: 업그레이드만으로는 미러가 켜지지 않는다(`sync.json` `gtasks` 기본 false, Todo의 **새** 로그인만 켠다). 범위가 없거나 구글이 거절하면 한 번 꺼지고 "다시 로그인" 상태가 된다. 범위 기록도 지우므로 CLI `tasks on`이 다시 동의를 받는다. 첫 회차 전에 데이터 폴더를 §7.3 백업에 복사하고, 복사가 안 되면 돌지 않는다. 다른 계정으로 로그인하면 옛 짝을 백업한 뒤 처음부터 다시 맞춘다. 이름으로 합친 목록은 토스트와 CLI 줄로 알린다.
- **미확인:** 실계정 첫 연결, 부모 이동에 하위 할일이 따라가는지, 숨긴 완료 하위가 이동을 막는지, #9 인라인 편집 UI 경로(헤드리스에서 포커스가 안 잡힘).

### E.11 최대화와 전체 화면 나누기 (2026-12-14, 기현님)
- 문제: 제목 띠 단추(⛶)와 제목 띠 더블클릭이 `set_fullscreen`이라 KDE·GNOME·Windows 모두에서 패널과 작업 표시줄까지 덮었다. 창 관리자가 정한 작업 영역에서 멈춰야 한다(기현님).
- 바뀜: 단추와 더블클릭은 창 관리자의 **최대화**(Slint `set_maximized`), `F11`·≡ 메뉴 "전체 화면"·`--fullscreen`·CLI `fullscreen`은 전체 화면 그대로. E.4의 [결정 F2](더블클릭 = 전체 화면)와 버튼 행을 이것으로 바꾼다.
- 단추: 아이콘 Material `crop_square`/`filter_none`(`Icons.maximize`·`restore`), 이름 "최대화"/"이전 크기로". 최대화나 전체 화면이면 켜진(lit) 모양이고 누르면 둘 다 끝낸다. 최대화 중 `F11`은 전체 화면으로, 다시 `F11`이면 보통 창으로.
- 공용(`glasslet_shell::native::Fullscreen`): `Big::{Max, Full}`을 `choose`로 고르고 `set`이 그 상태로 간다. 둘 다 "큰 상태"라 글래스는 각지고(`fullscreen` 속성), 끌기·크기 바꾸기가 꺼지고 보통 창 자리를 따로 둔다. 최대화 크기는 작업 영역이라 `screen_sized`가 모니터와 작업 영역 둘 다 본다(Qt가 상태보다 크기를 먼저 보내도 보통 자리로 저장하지 않는다). 창 관리자가 한 최대화(Super+↑)도 `sync`가 따라가 글래스가 각진다. Slint 창의 내장 `maximized` 속성과 겹치지 않게 앱 속성 이름은 `maxed`.
- Windows: winit이 테두리 없는 최대화 창의 `WM_NCCALCSIZE`에 모니터 작업 영역을 돌려준다(winit `event_loop.rs`, `rcWork`). 그래서 백엔드 갈림이 없다.
- 저장: `window.json`에 `"maximized": true`(전체 화면이면 `"fullscreen": true`). 다음 시작에 같은 상태로 연다.
- 여는 길: IPC `{"cmd":"maximize","on":…}`, 앱 인자 `--maximize [on|off|toggle]`, CLI `glasslet-cli day|todo maximize [on|off]`.
- **확인함(격리 세션, 빈 CONFIG·STATE·DATA·SECRETS):** 중첩 gnome-shell 1280×800(상단 막대 32px), Qt Wayland: 최대화 1280×768, 최대화 중 전체 화면 1280×800, 끄면 760×580(Todo 440×620), 최대화로 닫고 다시 켜면 최대화, `window.json`은 보통 크기 + `maximized`. 중첩 KWin + plasmashell(패널 46px): 최대화 1280×754, 전체 화면 1280×800, 끄면 보통 크기. Day·Todo 모두. Windows 11 VM(1920×1080, 작업 영역 1920×1032): 최대화 `IsZoomed` 참, 창 사각형 −8,−8,1936×1048(보이는 영역 = 작업 영역, 작업 표시줄이 보임), 전체 화면 1920×1080, 끄면 원래 자리·크기. 헤드리스 sway에서 각진 모서리와 단추 아이콘. 경고 0(Linux, Windows check, Android Day·Todo의 알려진 오탐만).
- **미확인:** 기현님의 실제 GNOME·KDE 세션, X11 세션, Wayland에서 창 관리자가 시작한 최대화 뒤 보통 자리(작업 영역 크기를 Qt가 알려 주지 않는 경우).

---

## F. 시험 안전: 진짜 구글 계정을 건드리지 않기

지금.
- 키체인은 `glasslet_shell::secrets::{set,get,delete}`(`crates/glasslet-shell/src/secrets.rs`). Linux `secret-tool`, macOS `security`, Windows 자격 증명 관리자.
- **만들었다(2026-12-06, 결정 F3):** 시험 실행이면 키체인 대신 파일. `GLASSLET_SECRETS_DIR=<폴더>`가 있으면 그 폴더, 없으면 덮어쓴 Suite 폴더(`GLASSLET_CONFIG_DIR` → `STATE_DIR` → `DATA_DIR` 순)의 `secrets/`. 파일 이름은 `hex(service).hex(key)`(폴더 밖을 가리킬 수 없다), 모드 0600. `glasslet-cli --config-dir X`도 같다(`GLASSLET_SECRETS_DIR=X/secrets`를 스스로 건다). 그래서 시험 실행에는 진짜 구글 토큰이 없고, 동기화는 진짜 계정에 닿지 못한다. 단위 시험 `secrets::tests::file_store_round_trip`.
- **아직 없는 것:** `GLASSLET_NO_SYNC`, `GLASSLET_GOOGLE_API`(아래 2·3). 시험 실행에서 로그인을 누르면 여전히 진짜 브라우저로 진짜 구글 로그인이 열린다(토큰은 파일로 간다). 그래서 "설정 페이지의 로그인·동기화 줄은 누르지 않는다" 규칙은 그대로다.
- 그래도 빈 `GLASSLET_CONFIG_DIR`이면 시작 동기화는 안 돈다. "로그인됨"은 `<config>/sync.json`의 `google:true`가 있어야 하고(`glasslet-drive/src/account.rs:73`), Day는 `<config>/day/accounts.json`의 계정이 있어야 한다(`glasslet-day/src/sync.rs:160,177`).
- 남는 위험: 시험 중에 **로그인·로그아웃·미러 켜기**를 누르면 진짜 키체인 항목을 쓰거나 지운다. 그리고 S1 뒤에는 Day도 같은 항목을 쓴다.
- `GLASSLET_NO_SYNC`·`GLASSLET_OFFLINE`·API 주소 바꾸기는 없다. API 주소는 상수(`google.rs:19`, `gtasks/api.rs:16`).

- 이미 있는 것: `glasslet_shell::paths::is_scratch()`(`paths.rs:85-87`). `GLASSLET_CONFIG_DIR`·`DATA_DIR`·`STATE_DIR` 중 하나라도 있으면 참이고, 지금은 소리·알림·자동 시작을 막는 데 쓴다.

제안(4번 일의 첫 조각으로 만든다). **[결정 F3]** `is_scratch()`이면 아래 1을 자동으로 켠다(키체인 대신 `<config>/secrets/`). 그러면 헤드리스 시험은 지금 쓰는 `GLASSLET_CONFIG_DIR` 하나로 안전해진다. 다만 `GLASSLET_CONFIG_DIR`을 실사용에 쓰는 설치가 있으면 그 로그인이 풀리므로 결정이 필요하다.
1. `GLASSLET_SECRETS_DIR=<폴더>`: 키체인 대신 그 폴더의 파일을 쓴다(`secrets.rs`의 세 함수 맨 앞에서 갈림). 시험 전용. 이름에 "test"가 없어도 되지만 릴리스 도움말에는 싣지 않는다.
2. `GLASSLET_NO_SYNC=1`: 두 앱의 동기화 틱과 로그인 시작이 아무것도 안 한다("시험 모드라 동기화 안 함" 토스트 한 번). 걸 곳: `glasslet-day/src/sync.rs`의 `tick`, `glasslet-todo/src/sync.rs`의 `start`, `glasslet-settings-sync/src/auto.rs:148`.
3. 가짜 서버 시험이 필요하면 `GLASSLET_GOOGLE_API=<http://127.0.0.1:포트>`(운영 Transport는 https와 localhost만 허용하므로 그 규칙 안). `GLASSLET_SECRETS_DIR`이 함께 있을 때만 듣는다(진짜 토큰이 가짜 서버로 가지 않게).
4. CLAUDE.md "Verify on a headless display"에 한 줄: 헤드리스 시험은 `GLASSLET_CONFIG_DIR` + `GLASSLET_SECRETS_DIR` + `GLASSLET_NO_SYNC=1`을 항상 같이.
- 이 변수들이 생기기 전(1~3번 일)의 규칙: 빈 `GLASSLET_CONFIG_DIR`만 쓰고, **설정 페이지의 로그인·동기화 줄은 누르지 않는다.**

---

## G. 일 나누기와 확인

### G.1 순서와 파일
**1. shell 전체 화면** (작다)
- `crates/glasslet-shell/src/native.rs`(`Fullscreen`), `window.rs`(시작 때 복원), `crates/glasslet-ui/ui/shell.slint`(`MoveHandle` 끄기, `GlassPanel` 틀이 속성을 따르게), `icons.slint`(버튼 아이콘).
- Day: `ui/app.slint`(속성·버튼·`F11`), `src/main.rs`(`remember_geometry`, IPC, 키), `src/settings.rs:115`(`save_window`에 `fullscreen`).
- Todo: `ui/app.slint`, `src/main.rs:2245`, 상태 저장.
- CLI: `crates/glasslet-cli/src/day.rs`, `todo.rs`.
- 시험: `Fullscreen::normal_geometry` 단위 시험(창 없이 되는 부분), 헤드리스에서 들어가기·나오기·다시 켜기.

**2. Day**
- 2a 키 바꾸기(C.2 전부) + 도움말 + 문서. 먼저, 혼자 커밋.
- 2b 팝오버 둘: 빠른 만들기(M1)·자세히(M3). `ui/parts.slint` 새 부품, `src/main.rs`.
- 2c 끌기 로직은 core에: `crates/glasslet-day-core`에 "픽셀 → 날·분(맞춤) → 새 시작·길이" 순수 함수 + 단위 시험. `.slint`는 좌표만 넘긴다(로직은 core에만, CLAUDE.md).
- 2d 격자 끌기 M2·M5·M6(`ui/grid.slint`), 종일 띠 M7, 월 M9(`ui/parts.slint` `MonthCellView`), 그 뒤 M8.
- 2e 옆 패널(작은 달력) M14, 날짜 숫자 M10.
- 모든 끌기는 놓으면 되돌리기 토스트, 반복은 범위 묻기, 가장자리에서 자동 스크롤, 움직임은 `Motion.hover`·`Motion.move`.

**3. Todo**
- 3a 키 바꾸기(C.3) + 도움말 + 문서.
- 3b 제자리 고치기(T2, `Enter`). `ui/parts.slint` `TaskRowView`, `src/main.rs`.
- 3c 하위 할 일 모델(B.5 ①~③): `crates/glasslet-todo-core/src/model.rs` + 파일 형식 + `glasslet-todo-sync` 병합 + 계약 문서 + CLI(`todo add --parent`, `todo indent`).
- 3d 끌기 T5·T6: 순서 계산은 core(`order` 문자열, `model.rs:213`), 줄은 `ui/parts.slint`.
- 3e 정렬·별표 보기(T9·T10).

**4. 동기화**
- 4a 안전 변수(F) — 실제로는 **가장 먼저** 넣어도 된다(작고, 뒤의 모든 헤드리스 시험이 쓴다).
- 4b S2(도움말 글), S3, S6.
- 4c S1(결정 S-c가 ㉯·㉰일 때만): `glasslet-day-sync/src/{account,service}.rs`, `glasslet-day/src/sync.rs`, `glasslet-drive/src/account.rs`, 옛 토큰 옮기기. `docs/GOOGLE-SIGN-IN.md`·`SUITE-SYNC-DESIGN.md`.
- 4d S8·S9·S10: `glasslet-todo-sync/src/gtasks/*`, `service.rs`, `glasslet-todo/src/{sync,pages}.rs`, CLI `todo sync tasks import`.
- 4e S11(3c 뒤), S4.
- 4f 실계정 확인(G.4).

모델 배정(지침): 1·2a·3a·4a·4b = sonnet 구현 / opus 검증. 2c·2d·3c·3d·4c·4d = opus 구현 / fable 검증.

### G.2 자동 시험
- `cargo test --workspace`. 새 시험: 끌기 좌표 함수(day-core), 하위 할 일 병합·순서(todo-core, todo-sync), 미러의 `parent`·가져오기(가짜 Tasks 서버 `gtasks/fake.rs`), `Fullscreen::normal_geometry`, 도움말 표의 키가 `fn key`에 모두 있는지(표 ↔ 코드 시험).
- `cargo clippy --workspace`, 릴리스 빌드 뒤 `target/release/glasslet-day`·`glasslet-todo` 크기 비교(새 의존성 없음이 목표).

### G.3 헤드리스 확인 (CLAUDE.md의 길, 빈 `GLASSLET_CONFIG_DIR` + F의 변수)
- 키: `GLASSLET_DEBUG_KEYS=1`로 받은 키 확인. Day `wtype -k Delete 'j' 'k' 'c' …`를 **한 번의 wtype**으로. 고정 키: `wtype -M ctrl`.
  - Day: `j n k p r t s g c q e z ? + - = b i` 하나씩, `Backspace`, `F11`.
  - Todo: `Enter`(제자리 고치기 → 아래 새 줄), `. + = - [ ] a`, `Ctrl+↑↓`, `Ctrl+Shift+↑↓`, `Ctrl+/`, `F11`.
- 끌기: `tools/vp/vp W H m X Y d 272 s 80 m X2 Y2 u 272`. 빈 격자 끌기 → 팝오버, 블록 옮기기, 아래 가장자리, 종일 띠, 월 칸, Todo 줄 순서·들여쓰기·목록으로.
- 문턱 안의 작은 움직임은 클릭이어야 한다(접근성).
- 전체 화면: 들어가기 → `grim`으로 출력 전체를 채우고 모서리가 각진지, 나오기 → 전의 크기·자리, 전체 화면에서 닫고 다시 켜기, 좁은 창에서 들어가기. 창 자리는 rootful `Xwayland :9`에서도.
- 밝기 둘: `GLASSLET_SYSTEM_LOOK=light`·`dark`로 팝오버·유령 블록·끌기 표시·전체 화면 틀.
- 움직임 줄이기 켬/끔.
- 프로세스는 PID로 끈다.
- A.2·A.4의 "관찰된 동작"을 실제 구글 화면과 한 번 맞춰 본다(기현님 브라우저, 읽기만).

### G.4 실계정 확인 (기현님 허가 뒤에만, 한 건씩)
1. 콘솔 D.4의 1·2.
2. `glasslet-cli day sync --dry-run`으로 바뀔 것만 본다. 시험용 캘린더 하나, 시험용 Tasks 목록 하나를 먼저 만든다.
3. 양쪽에서 만들기·고치기·지우기·반복 회차 하나씩, 충돌 한 번.
4. 결과를 이 문서와 TODO-SYNC-DESIGN §21·DAY-DESIGN §30에 "확인함/미확인"으로.

### G.5 열린 결정 모음
| # | 물음 | 제안 |
|---|---|---|
| D1 | Day `C`와 `Q` | `C` = 빠른 만들기 팝오버, `Q` = 자연어 한 줄 |
| D2 | Day `+` = 캘린더 추가 | 구글대로 |
| D3 | 끌기 맞춤 15분(구글) / 30분(지금 키) | 끌기 15분, 키 30분 |
| T1 | Todo `Enter`·제목 클릭 = 제자리 고치기 | 구글대로. 자세히는 `E`·더블클릭 |
| T3 | 옆줄 "별표" 보기 | 넣는다 |
| S-a | 참석자 | 읽기만(보이고, 고치지 않음) |
| S-b | 로그인하면 Tasks 미러를 기본 켬 | 켬(첫 동의에 tasks 범위 포함) |
| S-c | Day의 구글 로그인을 Suite 로그인과 합칠지(D.1 S1) | ㉰ 잇기만, 여러 계정은 유지 |
| F3 | 시험 실행(`is_scratch`)이면 키체인을 자동으로 파일로 돌릴지(F) | 그렇다 |
| F1 | 전체 화면으로 닫으면 전체 화면으로 열기 | 그렇다 |
| F2 | 제목 띠 더블클릭 = 전체 화면 | 그렇다 |

## H. 옆 막대: 넓은 창과 좁은 창 (2026-12-08)

기현님 지시(2026-12-08): Todo의 넓은 창·좁은 창(TODO-DESIGN §25)과 같은 틀을 Day에도 쓴다. 왼쪽 판에는 구글 캘린더 웹의 왼쪽 열처럼 만들기, 작은 달력, 캘린더 목록이 들어간다.

### H.1 언제 넓고 언제 좁은가

| 창 | 기준 | 옆 막대 |
|---|---|---|
| 데스크톱·태블릿 | 폭 880 px 이상, 터치는 840 dp (`side-fits`) | 보기 왼쪽에 늘 보인다 (폭 228 px) |
| 데스크톱·태블릿 | 그 미만 (`panel-mode`) | 판으로 숨어 있다가 패널 단추나 B로 왼쪽에서 미끄러져 들어온다 |
| 휴대폰 (600 dp 미만) | | 같은 판. 맨 왼쪽 위 패널 단추로 연다 |

- 520 px 미만의 "오늘" 판(§E.6)과 640 px의 대화상자 기준은 그대로다. 옆 막대 기준과 따로 움직인다.
- 처음 여는 창의 기본 폭은 760 px이라 처음에는 좁은 창이다. 넓히면 옆 막대가 나온다.

### H.2 옆 막대의 내용 (위에서부터)

1. **만들기**: 둥근 큰 단추. C와 같은 일을 한다. 데스크톱은 빠른 만들기 카드, 휴대폰은 전체 편집 화면이다.
2. **작은 달력**: « ‹ 연월 › » 단추로 한 해나 한 달씩 넘긴다. 바퀴로도 넘어간다. 날짜를 누르면 큰 보기가 그날로 간다. 보기 종류는 그대로다. 오늘은 테 두른 동그라미, 지금 고른 날은 채운 동그라미로 보인다. 일정이 하나라도 있는 날은 숫자 밑에 둥근 점이 찍힌다(보이는 캘린더의 일정만, 기현님 2026-12-08). 점은 강조색이고, 고른 날에서는 흰색, 다른 달의 날에서는 옅다. 주·4일 보기에서는 큰 보기에 보이는 날들이 옅은 띠로 묶인다. 큰 보기가 다른 달로 가면 작은 달력도 따라간다. 단추로 넘긴 달은 다음에 고른 날이 바뀔 때까지 그대로 둔다.
3. **내 캘린더**: 캘린더마다 그 색의 체크 상자, 이름, ⋮. 줄을 누르면 보이기와 숨기기가 바뀐다. **모두 꺼도 된다**(Todo와 다르다. 구글 캘린더도 그렇다). 머리의 +는 새 캘린더다.
   - 데스크톱: 세로 ⋮ 단추나 오른쪽 클릭이 메뉴(색, 이름 바꾸기, 기본으로, 휴지통)를 연다. B로 목록에 키를 주면 ↑ ↓로 고르고 스페이스로 켜고 끄며, 메뉴 키나 O로 고른 캘린더의 메뉴를 연다. Esc로 나온다.
   - 휴대폰: ⋮이 없다. 줄을 길게 누르면 같은 메뉴가 뜬다.
4. **다른 캘린더**: 공휴일, 할 일 마감(데스크톱만). 체크 상자만 있고 메뉴는 없다.

### H.3 좁은 창의 판

- 데스크톱: ≡는 제목 막대 왼쪽 끝에 그대로 있다. 패널 단추는 그 **아래**, 내용의 왼쪽 위(‹ 오늘 › 줄의 맨 앞)에 있고 이전 단추와는 가는 세로줄로 나뉜다(기현님, 2026-12-08). 판은 그 줄 아래에서 열리므로 패널 단추가 가려지지 않고, 열린 동안 밝게 켜진다.
- 휴대폰: 위 막대가 패널 단추 · ≡ · 달 이름 ▾ · 동기화 · 검색 · 오늘이다. ≡는 메뉴(일정 목록, 1일, 3일, 주, 월, 빠른 추가, 지금 동기화, 색, 휴지통, 설정)를 연다. 예전 서랍(☰)은 없어졌고 그 항목은 이 메뉴와 ‹ 판으로 나뉘었다. 도움말은 여전히 뺀다.
- 판 폭은 데스크톱 min(300, 창의 85%), 휴대폰 min(320, 화면 − 56). 나머지는 어두운 막이 덮는다.
- 판에서 만들기나 날짜를 누르면 판이 닫힌 뒤 그 일을 한다. 체크 상자, ⋮, 달 넘기기는 판을 연 채로 둔다.
- 닫기: 패널 단추, B, Esc, 막 누르기, 안드로이드 뒤로(밀기로는 닫지 않는다, H.4). 뒤로의 순서에서 판은 메뉴·팝업·숫자판·달력·색 다음, 빠른 만들기·편집 앞이다.
- 패널 단추의 아이콘은 `glasslet-ui`의 `PanelIcon`이다. 창 틀과 왼쪽 칸을 그리고, 판이 열린 동안 왼쪽 칸이 채워지며 넓어진다(Motion.move). 예전 꺾쇠(‹)는 기현님 지시로 바꿨다(2026-12-10). Todo도 같은 아이콘을 쓴다.

### H.4 휴대폰의 밀기

- Day의 좌우 밀기는 온전히 달력 넘기기다(기현님, 2026-12-08). 월·시간 보기에서 이전·다음 기간으로 가고, 다른 일은 하지 않는다. Todo와 달리 판을 여닫는 밀기는 없다.
- 판은 패널 단추로 열고 패널 단추, 막 누르기, 뒤로로 닫는다.
- 일정(목록) 보기는 예전처럼 밀기가 없다.

### H.5 창 폭이 바뀔 때

- 넓음 → 좁음: 옆 막대 자리가 `Motion.move`로 줄고 막대는 흐려진다. 판은 닫힌 채로 시작한다.
- 좁음 → 넓음: 열린 판은 닫히고 옆 막대가 된다.
- 키를 받던 캘린더 목록(B)은 폭이 바뀌면 놓는다.

### H.6 움직임

판 열기는 `Motion.move`·`Ease.out`, 닫기는 `Ease.both`. 막은 `Motion.pop`으로 흐려진다. 작은 달력은 달을 넘긴 쪽에서 미끄러져 들어온다(날짜 고르기 창과 같다). 체크 상자의 채움과 ✓는 `Motion.pop`으로 바뀐다. 움직임 줄이기에서는 미끄러지지 않고 흐려지기만 한다(UX §9).

### H.7 코드

- 작은 달력은 `glasslet-ui/ui/date.slint`의 `MiniMonth`다. Todo나 다른 앱도 쓸 수 있도록 Suite 쪽에 두었다. 단추 이름은 앱이 넘긴다(공용 파일이 앱의 번역표에 낱말을 더하지 않게).
- 날짜 칸 만들기는 `view::date_cells` 하나를 날짜 고르기 창과 작은 달력이 같이 쓴다.
- 옆 막대는 `app.slint`의 `DaySide` 하나를 넓은 창의 자리와 좁은 창의 판에 두 번 놓는다. Todo의 옆 막대·판과 합치는 일은 나중으로 미룬다. 지금은 두 앱이 같은 규칙(880 기준, 패널 단추 자리, 막)을 따로 그린다.
