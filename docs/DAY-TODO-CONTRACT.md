# Day·Todo 연동 계약 (설계, 구현 전) — v2

v2(2026-12-02): 두 설계서의 계약 변경 제안을 받아 정리. 데이터 변경은 언제나 주인 core로, 수신함은 화면 일만.

Glasslet Day(일정)와 Glasslet Todo(할일)가 서로, 그리고 Clock·Memo·CLI와 맞물리는 약속.
두 앱의 설계서 [DAY-DESIGN.md](DAY-DESIGN.md), [TODO-DESIGN.md](TODO-DESIGN.md)는 이 문서를 따른다. 여기서 바꾸면 두 문서를 같이 고친다.
기존 약속은 그대로 쓴다: 알림 폴더·acks·수신함·열기 경로는 [CLOCK-DESIGN.md](CLOCK-DESIGN.md) 6절, 반복·음력·공휴일은 4절과 `glasslet-cal-core`.

## 1. 주인과 쓰기 규칙
- **한 파일엔 주인 하나.** Day 데이터는 Day가, Todo 데이터는 Todo가 주인. 다른 앱과 CLI는 주인 앱의 core crate(`glasslet-day-core`, `glasslet-todo-core`)를 통해서만 읽고 쓴다. 파일 형식을 직접 파싱하는 코드는 core 밖에 두지 않는다.
- 쓰기는 core가 잡는 **잠금 파일 + 원자적 저장**(SUITE-PLAN). 켜진 GUI는 mtime 변화로 다시 읽는다.
- **데이터를 바꾸는 일은 언제나 주인 core로 직접**(만들기·체크·고치기 모두, 주인 앱이 켜져 있어도). 켜진 주인 앱은 mtime으로 다시 읽고 id 기준으로 합친다. 그래서 GUI는 편집을 바로 저장하고 메모리에만 든 변경을 오래 들고 있지 않는다.
- **수신함은 화면 일에만**(창 보이기·열기·이동·값 채운 새 창). 데이터 변경을 수신함으로 보내지 않는다. 만든 쪽이 id를 바로 알아 링크를 양쪽에 쓸 수 있다.
- Clock은 `glasslet-day-core`·`glasslet-todo-core`를 링크해도 된다(UI 없음, 크기는 재서 기록): 마감·일정 읽기, 울림 창의 "완료", 알림 다시 쓰기(5절).
- 데이터 위치: `<data>/glasslet/day/`, `<data>/glasslet/todo/` (Linux `~/.local/share`, Windows `%APPDATA%`). 시험용 덮어쓰기 `GLASSLET_DAY_DIR`, `GLASSLET_TODO_DIR`(Memo의 `GLASSLET_MEMO_DIR`와 같은 방식). 설정은 `~/.config/glasslet/day|todo/`.

## 2. 식별자와 링크
- id: 만들 때 정한 뒤 바뀌지 않는 문자열. Day 일정 = .ics `UID`와 같은 값, Todo 할일 = ULID 류 26자. 반복의 한 회차 = `id@회차 시작`(RFC 5545 RECURRENCE-ID, 예 `abc@2026-12-24T14:00`, 종일은 `abc@2026-12-24`). 회차 시각은 시리즈 시작 시간대의 벽시계 시각.
- 나누기: **마지막 `@`**에서 나누되 오른쪽이 `YYYY-MM-DD` 또는 `YYYY-MM-DDTHH:MM[:SS]`로 읽힐 때만 회차. 아니면 전체가 id(가져온 UID `x@google.com`).
- 링크로 쓸 수 없는 UID(`valid_open` 실패)는 가져올 때 새 id를 주고 원래 값은 `X-GLASSLET-ORIG-UID`에 둔다(다시 가져올 때 같은 일정으로 알아봄).
- **링크 하나의 모양**: 객체는 `{"app":"day|todo|memo|clock","id":"…"}`(CLOCK 6.1의 `open`과 같음), 글 속에서는 URI `glasslet:<app>/<id>`(id는 퍼센트 인코딩). Memo md 본문, CLI 출력, .ics(`X-GLASSLET-LINK`)가 모두 이 모양을 쓴다. 검증은 `reminders::valid_open`.
- 일정·할일은 `links: [링크 객체…]`를 가질 수 있다. 링크는 단방향 저장, 반대쪽 표시는 그때 찾아 계산(역색인 캐시는 각 앱 안에서만).
- 대상이 사라진 링크는 지우지 않고 흐리게 "찾을 수 없음"으로 보인다(휴지통에서 되돌리면 다시 살아남).

## 3. Todo 마감 → Day 표시
- Day는 `glasslet-todo-core`의 읽기 함수 `due_between(from, to) -> [DueItem]`로 기간 안 마감 할일을 얻는다. `DueItem = {id, title, due(날짜 또는 날짜+시각), done, list, tint, star, recurring}`. Clock의 "오늘 한 줄"·시계판 점도 같은 함수(Day 쪽은 day-core의 기간 읽기)를 쓴다.
- 표시: 월 보기 칸에는 일정 아래 작은 체크 동그라미 줄, 주·일 보기에는 종일 띠(날짜만) 또는 그 시각의 얇은 표식(시각 있음). 일정과 섞이지 않게 모양을 다르게.
- Day에서 체크 = 1절대로 todo-core `done` 직접. 누르면 Todo에서 열기(`glasslet:todo/<id>`).
- Day 설정 "할일 마감 보이기"(기본 켬)와 목록 거르기. Todo가 설치되지 않았거나 데이터가 없으면 조용히 빈 결과.
- 반복 할일은 **열린 회차 하나**만 보인다(Todo 쪽 모델과 일치). 앞날 회차를 미리 펼치지 않는다.

## 4. 서로 만들기 (창 사이 끌어놓기는 하지 않음)
- Todo → Day "**시간 잡기**": 할일에서 날짜·시각·길이를 골라 Day 일정을 만든다(day-core `create`), 일정 `links`에 할일, 할일 `links`에 일정.
- Day → Todo "**할일로**": 일정에서 할일을 만든다(마감 = 일정 시작, 링크 양쪽).
- 둘 다 CLI로도: `todo plan ID --at … --for …`, `day todo ID`.

## 5. 알림 (Clock이 울린다)
- Day는 `reminders/day.json`, Todo는 `reminders/todo.json`에 다음 울릴 회차만 쓴다(CLOCK 6.1). 쓰는 코드는 주인 core의 `reminders::sync()` 하나: GUI·CLI가 데이터를 쓸 때마다 같은 잠금 안에서 부른다.
- 주인 앱이 꺼져 있어도 반복이 이어지도록 **Clock이 그 항목을 울린 뒤와 하루 한 번 `day_core::reminders::sync()`·`todo_core::reminders::sync()`를 부른다**(쓰기는 여전히 주인 core, 1절과 맞음). 항목의 `rrule`은 이 호출이 없는 옛 Clock을 위한 보조이고, 예외·음력이 없는 단순 시리즈와 **마감일 기준** 반복 할일에만 넣는다(완료일 기준은 다음 날짜를 미리 알 수 없음).
- `actions`: Day `["open"]`, Todo `["done","open"]`. Clock 울림 창(알림이든 집중 타이머 끝이든)의 "완료"는 todo-core `done`을 직접 부르고 ack `done`도 남긴다. Todo의 `apply_acks`는 키 `todo:<id>@<at>`로 멱등이라 두 번 와도 같다. "완료"는 열린 회차 하나만 끝낸다.
- 알림 시각은 상대값으로 저장(`-10m`, 종일은 `-1d@09:00`)하고 `reminders/*.json`에는 계산된 절대 시각만.
- 할일 → 집중 타이머: Clock 수신함 `{"cmd":"timer.start","dur":"25m","label":…,"link":{"app":"todo","id":…}}`(CLOCK 6.4).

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
- 공통 옵션은 SUITE-PLAN 그대로: `--json`, `--config-dir`, 표준입력, 종료 코드 0/1/2, 삭제는 휴지통 + `restore`, `--purge`만 영구.
- `--json` 출력은 버전 필드 `{"v":1,…}`를 가진 객체 또는 배열, 시각은 RFC 3339(오프셋 포함) + 따로 `tz`(IANA 이름) 필드, 날짜만이면 `YYYY-MM-DD`. **`end`는 배타**: 종일 일정의 `end`는 마지막 날의 다음 날짜. 두 앱이 같은 필드 이름(`id`, `title`, `start`, `end`, `due`, `done`, `links`, `tint`)을 쓴다.
- 날짜 인자는 6절 `parse_when`(`--at 내일 3시` 가능). 해석 결과가 모호하면 종료 코드 2와 후보를 알려 준다.
- 사람용 출력은 표, 에이전트용은 `--json`. `ls`는 기간 거르기(`--today|--week|--month|--from/--to`)를 두 앱이 같은 문법으로. Todo는 보기 거르기 `--view today|upcoming|overdue|done|all`을 더한다. 반복 할일의 기준은 `--repeat-from due|done`.
- 함께 보기: `glasslet-cli agenda [--today|--week] [--holidays]` = Day 일정 + Todo 마감(+ 공휴일)을 시각순으로 섞은 한 목록(cli가 두 core를 읽음). 줄마다 `kind: event|todo|holiday`.

## 9. 같이 지켜야 할 것
- 틴트 여섯(공용), 앱마다 밝기 모드, 그린 글래스, 짧은 움직임(UX-GUIDELINES 9절), 팝업은 제목 띠 클릭으로 닫힘, 한 키 조작, 고정 키는 `OsModifiers`.
- Day의 캘린더 색과 Todo의 목록 색은 **같은 틴트 여섯 중 하나**. 다른 색표를 만들지 않는다.
- 네트워크 없음(구글 동기화 등은 나중, 따로 결정).
