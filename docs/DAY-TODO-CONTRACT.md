# Day·Todo 연동 계약 (설계, 구현 전) — v3

v2(2026-12-02): 두 설계서의 계약 변경 제안을 받아 정리. 데이터 변경은 언제나 주인 core로, 수신함은 화면 일만.
v3(2026-12-02): Fable 감수 1·2회차 반영. 앞 절도 10절에 맞춰 고쳤고, 어긋나면 10절이 우선한다.

Glasslet Day(일정)와 Glasslet Todo(할일)가 서로, 그리고 Clock·Memo·CLI와 맞물리는 약속.
두 앱의 설계서 [DAY-DESIGN.md](DAY-DESIGN.md), [TODO-DESIGN.md](TODO-DESIGN.md)는 이 문서를 따른다. 여기서 바꾸면 두 문서를 같이 고친다.
기존 약속은 그대로 쓴다: 알림 폴더·acks·수신함·열기 경로는 [CLOCK-DESIGN.md](CLOCK-DESIGN.md) 6절, 반복·음력·공휴일은 4절과 `glasslet-cal-core`.

## 1. 주인과 쓰기 규칙
- **한 파일엔 주인 하나.** Day 데이터는 Day가, Todo 데이터는 Todo가 주인. 다른 앱과 CLI는 주인 앱의 core crate(`glasslet-day-core`, `glasslet-todo-core`)를 통해서만 읽고 쓴다. 파일 형식을 직접 파싱하는 코드는 core 밖에 두지 않는다.
- 쓰기는 core가 잡는 **잠금 파일 + 원자적 저장**(SUITE-PLAN). 켜진 GUI는 mtime 변화로 다시 읽는다.
- **데이터를 바꾸는 일은 언제나 주인 core로 직접**(만들기·체크·고치기 모두, 주인 앱이 켜져 있어도). 켜진 주인 앱은 mtime으로 다시 읽고 id 기준으로 합친다. 그래서 GUI는 편집을 바로 저장하고 메모리에만 든 변경을 오래 들고 있지 않는다.
- **수신함은 화면 일에만**(창 보이기·열기·이동·값 채운 새 창). 데이터 변경을 수신함으로 보내지 않는다. 만든 쪽이 새 id를 바로 안다.
- Clock은 `glasslet-day-core`·`glasslet-todo-core`를 링크해도 된다(UI 없음, 크기는 재서 기록): 마감·일정 읽기, 울림 창의 "완료", 알림 다시 쓰기(5절).
- 데이터 위치: `<data>/glasslet/day/`, `<data>/glasslet/todo/` (Linux `~/.local/share`, Windows `%APPDATA%`). 시험용 덮어쓰기 `GLASSLET_DAY_DIR`, `GLASSLET_TODO_DIR`(Memo의 `GLASSLET_MEMO_DIR`와 같은 방식). 설정은 `~/.config/glasslet/day|todo/`.

## 2. 식별자와 링크
- id: 만들 때 정한 뒤 바뀌지 않는 문자열. Day 일정 = .ics `UID`와 같은 값, Todo 할일 = ULID 류 26자. 반복의 한 회차 = `id@회차 시작`(RFC 5545 RECURRENCE-ID, 예 `abc@2026-12-24T14:00`, 종일은 `abc@2026-12-24`). 회차 시각은 시리즈 시작 시간대의 벽시계 시각.
- 나누기: **마지막 `@`**에서 나누되 오른쪽이 `YYYY-MM-DD` 또는 `YYYY-MM-DDTHH:MM[:SS]`로 읽힐 때만 회차. 아니면 전체가 id(가져온 UID `x@google.com`).
- 링크로 쓸 수 없는 UID(`valid_open` 실패)는 가져올 때 새 id를 주고 원래 값은 `X-GLASSLET-ORIG-UID`에 둔다(다시 가져올 때 같은 일정으로 알아봄).
- **링크 하나의 모양**: 객체는 `{"app":"day|todo|memo|clock","id":"…"}`(CLOCK 6.1의 `open`과 같음), 글 속에서는 URI `glasslet:<app>/<id>`(id는 퍼센트 인코딩). Memo md 본문, CLI 출력, .ics(`X-GLASSLET-LINK`)가 모두 이 모양을 쓴다. 검증은 `reminders::valid_open`.
- 일정·할일은 `links: [링크 객체…]`를 가질 수 있다. **링크는 한쪽에만 저장**: 서로 만들기면 새로 만들어진 항목("시간 잡기"면 새 일정이 할일을, "할일로"면 새 할일이 일정을 가리킴), 사용자가 직접 붙이면 붙인 항목. 반대쪽 표시는 상대 core의 `links_to(app,id)`로 그때 계산(역색인 캐시는 각 앱 안에서만). 두 잠금에 걸친 반쪽 쓰기가 생기지 않는다.
- 대상이 사라진 링크는 지우지 않고 흐리게 "찾을 수 없음"으로 보인다(휴지통에서 되돌리면 다시 살아남).

## 3. Todo 마감 → Day 표시
- Day는 `glasslet-todo-core`의 읽기 함수 `due_between(from, to) -> [DueItem]`로 기간 안 마감 할일을 얻는다. `DueItem = {id, title, due(날짜 또는 날짜+시각), done, list, tint, star, recurring}`. Clock의 "오늘 한 줄"·시계판 점도 같은 함수(Day 쪽은 day-core의 기간 읽기)를 쓴다.
- 표시: 월 보기 칸에는 일정 아래 작은 체크 동그라미 줄, 주·일 보기에는 종일 띠(날짜만) 또는 그 시각의 얇은 표식(시각 있음). 일정과 섞이지 않게 모양을 다르게.
- Day에서 체크 = 1절대로 todo-core `done` 직접. 누르면 Todo에서 열기(`glasslet:todo/<id>`).
- Day 설정 "할일 마감 보이기"(기본 켬)와 목록 거르기. Todo가 설치되지 않았거나 데이터가 없으면 조용히 빈 결과.
- 반복 할일은 **열린 회차 하나**만 보인다(Todo 쪽 모델과 일치). 앞날 회차를 미리 펼치지 않는다.
- 하위 할일(2026-12-06, GCAL-PARITY B.5)은 파일 형식상 `parent`(같은 목록의 맨 위 할일 id, 한 단계)가 붙은 보통 할일이다. Day는 그 마감도 다른 할일처럼 한 줄씩 보여 준다(부모와 묶지 않는다).

## 4. 서로 만들기 (창 사이 끌어놓기는 하지 않음)
- Todo → Day "**시간 잡기**": 할일에서 날짜·시각·길이를 골라 Day 일정을 만든다(day-core `create`), 링크는 새 일정에만(2절).
- Day → Todo "**할일로**": 일정에서 할일을 만든다(마감 = 일정 시작, 링크는 새 할일에만).
- 둘 다 CLI로도: `todo plan ID --at … --for …`, `day todo ID`.

## 5. 알림 (Clock이 울린다)
- Day는 `reminders/day.json`, Todo는 `reminders/todo.json`을 쓴다(CLOCK 6.1). 쓰는 코드는 주인 core의 `reminders::sync()` 하나(10.2): GUI·CLI가 데이터를 쓸 때마다 같은 잠금 안에서, 그리고 Clock이 최종 ack를 쓴 뒤와 하루 한 번 부른다. 그래서 주인 앱이 꺼져 있어도 반복 알림이 이어진다.
- 항목에 `rrule`을 넣지 않는다. 스위트는 패키지 하나라 sync를 부르는 Clock과 Day·Todo가 함께 나간다.
- 항목의 `open.id` = `<id>@<회차>`(2절 모양). Clock은 회차를 떼어 `done(id, expect_due)`에 넘기고(10.3), ack 키에도 회차가 들어 있다.
- `actions`: Day `["open"]`, Todo `["done","open"]`. "완료"는 열린 회차 하나만 끝낸다.
- 알림 시각은 상대값으로 저장(`-10m`, 종일은 `-1d@09:00`)하고 `reminders/*.json`에는 계산된 절대 시각만.
- 할일 → 집중 타이머: Clock의 기존 `timer.start`(`dur_ms`, `label`, `link`) 그대로, `link.id` = `<id>@<회차>`.

## 6. 공용 로직과 부품
- `glasslet-cal-core`에 더한다: **날짜 말 해석기** `parse_when("내일 3시", now) -> When`(`When`은 원문에서 쓴 글자 범위를 함께 돌려줘 두 앱이 제목을 같은 방법으로 떼어 냄), **길이·범위** `parse_span`(`1시간`, `3시~5시`; CLI `--for`도 이것)(오늘·내일·모레·요일·`+3d`·`12/24`·`14:00`·`오후 2시`·`다음주 월`·영어 동등어), **상대 문구** `phrase::relative`("내일", "3일 후", "2일 지남"). Day 빠른 추가, Todo 빠른 추가, CLI `--at/--due`가 같은 함수.
- 반복 규칙·문구·음력·공휴일: `glasslet-cal-core`(Clock과 같은 `Rule`). Day 반복 일정, Todo 반복 할일, Clock 알람이 같은 시트와 같은 문구.
- `glasslet-ui`에 더한다: **`DatePicker`**(작은 월 격자, 공휴일 빨강, 음력 작은 글씨 선택, 오늘 표시), 기존 **`TimeKeypad`**, **반복 시트**(Clock 알람 시트의 반복 "더보기"를 꺼낸 것). Day·Todo·Clock·Memo 알림이 같은 부품.
- **빠른 추가 기호**는 Memo 필터 문법과 같게: `@이름` = 담는 곳(Day 캘린더, Todo 목록, Memo 보드), `#말` = 태그, `!` = 별표(Todo). 따옴표 안은 해석하지 않는다. 해석된 조각은 지울 수 있는 칩으로 보인다.
- 공통 설정(`shared.json`)에 더한다: `week_start`(`sun` 기본, `mon`), `date_style`. DatePicker·Day·Todo가 같은 값을 본다.

## 7. 수신함 명령 (`instance` 모듈)
| 앱 | 명령 |
|---|---|
| 공통 | `{"v":1,"cmd":"show"}`, `{"cmd":"open","id":…}`, `{"cmd":"quit"}` |
| Day | `{"cmd":"new","at":…,"end"|"for":…,"all_day":…,"cal":…,"title":…}`(값 채운 일정 시트를 열 뿐, 저장은 사용자가), `{"cmd":"goto","date":"2026-12-24"}` |
| Todo | `{"cmd":"new","title":…,"due":…,"list":…}`(값 채운 빠른 추가를 열 뿐) |

데이터를 바꾸는 명령(`done` 등)은 수신함에 없다(1절).

## 8. CLI (`glasslet-cli day|todo`)
- 공통 옵션은 SUITE-PLAN 그대로: `--json`, `--config-dir`, `--data-dir`, 표준입력, 종료 코드 0/1/2(day·todo 하위 명령), 삭제는 휴지통 + `restore`, `--purge`만 영구.
- `--json` 출력은 버전 필드 `{"v":1,…}`를 가진 객체 또는 배열, 시각은 RFC 3339(오프셋 포함) + 따로 `tz`(IANA 이름) 필드, 날짜만이면 `YYYY-MM-DD`. **`end`는 배타**: 종일 일정의 `end`는 마지막 날의 다음 날짜. 두 앱이 같은 필드 이름(`id`, `title`, `start`, `end`, `due`, `done`, `links`, `tint`)을 쓴다.
- 날짜 인자는 6절 `parse_when`(`--at 내일 3시` 가능). 모호하면 10.4의 기본값을 쓰고 stderr에 후보를 경고, `--strict`일 때만 종료 2.
- 사람용 출력은 표, 에이전트용은 `--json`. `ls`는 기간 거르기(`--today|--week|--month|--from/--to`)를 두 앱이 같은 문법으로. Todo는 보기 거르기 `--view today|upcoming|overdue|done|all`을 더한다. 반복 할일의 기준은 `--repeat-from due|done`.
- 함께 보기: `glasslet-cli agenda [--today|--week] [--holidays]` = Day 일정 + Todo 마감(+ 공휴일)을 시각순으로 섞은 한 목록(cli가 두 core를 읽음). 줄마다 `kind: event|todo|holiday`.

## 9. 같이 지켜야 할 것
- 틴트 여섯(공용), 앱마다 밝기 모드, 그린 글래스, 짧은 움직임(UX-GUIDELINES 9절), 팝업은 제목 띠 클릭으로 닫힘, 한 키 조작, 고정 키는 `OsModifiers`.
- Day의 캘린더 색과 Todo의 목록 색은 **같은 틴트 여섯 중 하나**. 다른 색표를 만들지 않는다.
- 네트워크 없음(구글 동기화 등은 나중, 따로 결정).

## 10. v3 확정 (Fable 감수 1회차, 앞 절보다 우선)
### 10.1 저장과 잠금
- **읽기-고치기-쓰기는 한 잠금 안.** 잠금을 잡은 뒤 파일을 다시 읽고, 고칠 때 본 (mtime, 크기, 해시)와 다르면 덮지 않고 그 앱의 충돌 길로 간다. GUI의 자동 저장도 같다.
- **잠금 파일은 동기화 폴더 밖** `<state>/day/lock`, `<state>/todo/lock`(Linux `~/.local/state/glasslet/…`). 기기 사이 잠금은 없다: 기기 사이 동시 편집은 동기화 프로그램의 충돌 사본으로 오고, 주인 core가 감지해 1차부터 알린다(토스트 + `doctor`, 원본은 휴지통에 보관). 조용히 무시하지 않는다.
- **한 번에 잠금 하나.** day 잠금과 todo 잠금을 겹쳐 잡지 않는다(교착 방지). 남의 core를 부를 때는 내 잠금을 놓은 뒤.
- 잠금 실패(기본 2초)·디스크 가득·읽기 전용: GUI는 편집을 메모리에 두고 "저장 안 됨" 표시와 재시도(지수 대기), 창을 닫을 때 경고. CLI는 종료 1과 이유.
- **읽기는 쓰지 않는다.** 읽다가 고칠 것(중복, 낡은 값)을 찾으면 표시만 하고 다음 사용자 쓰기 때 반영.
- 기기마다 다른 값(ack 반영 기록, 색인, 창 상태·크기)은 `<state>/day|todo/`(`state_root()` 아래)에. 동기화 폴더나 config에 두지 않는다. `<state>`의 색인·기록은 파일 안에 데이터 폴더 경로를 적고, 다르면 버리고 다시 만든다. 창 상태는 데이터와 무관하므로 이 검사에서 뺀다.
- 변경 감지: 새 의존성(`notify`) 없이 **1초 mtime 확인**(데이터 폴더와 `reminders/`), 창이 포커스를 얻을 때 전체 stat 한 번. 두 앱이 같다.
- 휴지통 보관은 두 앱 모두 30일, 색인 파일 없이 항목 파일 안에 지운 시각.

### 10.2 알림 sync (5절 고침)
- `reminders::sync()`가 쓰는 것 = **끝나지 않은 지난 항목** + **다음 회차**. 지난 항목은 (1) 원본 회차가 아직 열려 있고(안 끝남·안 지움) 알림 값이 그대로이며 (2) `at`+24시간 안이면 **ack와 상관없이** 남긴다. sync는 acks를 읽지 않는다. 남은 항목은 키가 살아 있어 Clock이 그 ack(닫음·다시 알림)를 지우지 않고, ack 있는 키를 다시 울리지 않는다. 그래서 닫은 알림이 되살아나지 않고, 다시 알림과 놓친 알람 표시도 지켜지며, 결과가 기기·시점과 무관해 서로 되쓰지 않는다. `done`은 원본 회차가 닫히므로 (1)로 빠진다. (3회차: ack 조건을 두면 Clock `clean_acks`가 ack를 지운 뒤 항목이 되살아났다.)
- Clock이 sync를 부르는 때: 울린 직후가 아니라 **그 회차의 최종 ack를 쓴 뒤**, 그리고 하루 한 번.
- 출력은 결정적(정렬), **내용이 같으면 쓰지 않는다**. sync는 자기 `reminders/<앱>.json`의 동기화 충돌 사본을 지운다(파생 값이라 잃을 것이 없음).
- **지난 항목은 이미 `reminders/<앱>.json`에 있던 것만 남긴다**(Day 구현 2026-12-03에서 확인). 알림 시각이 지난 뒤에 만든 항목은 쓰지 않는다: Clock은 ack 없는 지난 항목을 허용 시간(기본 10분) 안이면 울리고, 넘으면 "놓친 알림"으로 띄우기 때문이다. Todo의 sync도 같다.
- Clock에서 그 회차의 **최종 ack는 `done`·`dismissed`·`missed`**다(`snoozed`는 아님). sync는 잠금을 짧게(약 0.4초) 기다리고, 실패하면 Clock이 다음 박자에 다시 부른다.
- 항목에 `rrule`을 넣지 않는다(v3 2회차). Clock의 `other_next`는 `rrule`이 있는 지난 항목을 다음 날짜로 굴리므로, 지난 항목 유지와 겹치면 같은 회차가 두 번 울린다.
- 알림 항목 id는 회차와 상대값으로 만든다(`<id>@<회차>#-10m`). 순번을 쓰지 않는다.

### 10.3 Clock의 "완료"
- `todo_core::done(id, expect_due)`·`undone(id, expect_due)`: 열린(또는 되돌릴) 회차의 마감이 `expect_due`와 다르면 아무것도 안 한다(이미 넘어간 회차를 두 번 끝내거나 되돌리지 않음). Clock은 알림 항목 `open.id`·타이머 `link.id`의 `<id>@<회차>`를 `id::split`으로 나눠 넘긴다. 새 필드는 없다. 직접 `done`은 같은 쓰기에서 ack 키를 `<state>`의 반영 기록에 남긴다.
- 다른 기기의 완료는 할일 목록 파일의 동기화로 온다. 다른 기기 acks를 반영하지 않는다.
- ack 키 `todo:<id>@<회차>#-10m@<at>`에서 회차 떼기: 끝의 `@<at>`을 떼고 → `#…`을 떼고 → `id::split`(2절). 2절의 "마지막 `@`" 규칙을 키 전체에 바로 쓰지 않는다.
- 마감 없는 할일(집중 타이머 등)은 `link.id` = `<id>`뿐이고 `done(id, expect_due = 없음)`은 "열린 할일에 마감이 없을 때만" 맞는다.
- 집중 타이머 명령은 Clock 코드의 실제 꼴(`clock_core::cmd::timer_start(dur_ms, label, repeat, link)`)을 바꾸지 않고 쓴다.

### 10.4 시간
- **할일 시각은 떠 있는 벽시계**(`2026-12-24T14:00`, 시간대 없음, 종일은 날짜). JSON 출력은 현지 오프셋을 붙이고 `tz:null`. 일정은 시간대가 있다(`tz` = IANA, 종일은 날짜).
- `parse_when`은 시간대 없는 civil 값과 `ambiguous` 표시를 돌려준다. 시간대는 부르는 쪽이 붙인다.
- **모호한 말의 결정 규칙 하나**: 시만 있는 1~6시는 오후, 그 밖은 가장 가까운 앞날. GUI는 이 기본값을 쓰고 다른 후보를 칩으로 보인다. CLI도 기본값을 쓰고 stderr에 경고, `--strict`일 때만 종료 2.
- **종일 끝**: 사람이 넣는 끝(`--to`, `12/24~12/26`, 수신함 `end`)은 **포함**, 저장과 `--json`은 **배타**. 바꾸는 곳은 core 한 함수.

### 10.5 링크와 Memo
- Memo id는 상대 경로라 이름을 바꾸면 끊긴다. **Memo가 이름 바꾸기·옮기기 때 `day_core::relink`·`todo_core::relink(old,new)`를 부른다**(`memo.json`을 고치는 것과 같은 자리). Memo 쪽 작업으로 Memo 다음 판에 넣는다.

### 10.6 CLI 공통 (8절 보충)
| 항목 | 정함 |
|---|---|
| 종료 코드 | day·todo 하위 명령은 0 성공, 1 오류, 2 잘못된 사용법(`cli.rs` 상수). 새 값을 만들지 않는다(clock의 3은 clock 것) |
| 데이터 폴더 | 공통 `--data-dir`(루트), 앱별 `GLASSLET_DAY_DIR`·`GLASSLET_TODO_DIR` |
| 링크 인자 | `--link glasslet:todo/<id>`(URI 하나) |
| 시각 옮기기 | `mv ID --at …`(`--to`는 기간 끝에만 씀) |
| GUI 띄우기 | `day open ID`, `todo open ID` |
| 섞어 보기 | `agenda`만. `day ls`는 일정만 |
| `due_between` | 기간 안 마감 할일을 끝난 것도 포함해 `done` 값과 함께. `agenda`의 todo 줄 = `DueItem` 필드 그대로 + `kind` |

### 10.7 공통 키 (두 앱 같게)
| 동작 | 키 |
|---|---|
| 되돌리기 / 다시 | `U` / `Ctrl+Z`, `Ctrl+Y` |
| 고른 것 옮기기(순서·시각) | `Alt+화살표` |
| 고르기 넓히기 | `Shift+화살표` |
| 옮기기 상태(고정 키에 맞는 주 길) | `V` → 화살표로 옮김(순서·시각) → `Enter` 확정, `Esc` 취소 |
| 일정 길이 줄이기·늘리기(Day) | `[` `]` |
| 고른 것의 `⋯` 메뉴 | `O`, 메뉴 키. 메뉴에만 있는 동작이 없게 한다 |
| 새로 만들기 / 찾기 / 도움말 / 설정 | Day `C`(카드)·`Q`(빠른 추가 줄), Todo `N` / `/` / `F1`(Day `?`도) / `Ctrl+,`(Day `S`도) |
| 되돌리기(Day 덤) | Day는 `Z`도(구글 캘린더) |
- 끌기의 주된 대체는 키 한 번 + 시트(`E` → `TimeKeypad`)다. 걸린 수정 키는 한 번에 풀리므로 `Alt+화살표` 반복을 주 길로 삼지 않는다.
- 공용 시트(날짜·시각·반복·알림)는 **고르면 바로 반영 + `U`로 되돌리기**, 제목 띠 클릭·Esc는 닫기만. 두 앱이 같다.
- `DatePicker` 안 한 글자 키(`T` 오늘, `M` 다음 달, `W` 다음 주, `0` 지우기)는 부품의 것이라 두 앱 모두 같다.
- 누를 수 있는 것은 최소 28px(발 마우스). 그보다 작아지는 곳(월 칸의 칩)은 칸을 눌러 그날 목록을 열고 거기서 다룬다. 예외(2026-12-06, GCAL-PARITY): Day 월 칸의 칩은 구글처럼 클릭(자세히 카드)·끌기(옮기기)도 받는다. 28px 길(칸 → `Enter` 그날 목록)은 그대로다.
- Day는 구글 캘린더 키를 따르므로 `N`이 "다음 기간"이다(GCAL-PARITY C.1). 새로 만들기는 두 앱에서 키가 다르다.

### 10.8 공용 0차 (앱보다 먼저, 먼저 착수하는 앱의 첫 단계)
`glasslet-cal-core`: `parse_when`·`parse_span`·`phrase::relative` / `glasslet-shell`: `id`(ULID 생성 하나), `search`(Memo core에서 옮김), 잠금 위치 `<state>` / `glasslet-ui`: `DatePicker`, 반복 시트(Clock에서 꺼냄), md 렌더 부품(Memo 앱에서 꺼냄) / Clock: 두 core 링크, sync 호출, `done(id, expect_due)` 호출. 크기 증가는 재서 기록.
