# Glasslet Day 설계 (초안 3, 구현 전)

기준 문서: [SUITE-PLAN.md](SUITE-PLAN.md), 연동은 [DAY-TODO-CONTRACT.md](DAY-TODO-CONTRACT.md)(이하 "계약", v3)를 그대로 따른다. 계약 10절은 앞 절보다 우선한다. 화면·조작은 [UX-GUIDELINES.md](UX-GUIDELINES.md)와 [UI-CHECKLIST.md](UI-CHECKLIST.md), 반복·음력·공휴일·알림은 [CLOCK-DESIGN.md](CLOCK-DESIGN.md) 4~6절과 같은 코드. Todo 쪽은 [TODO-DESIGN.md](TODO-DESIGN.md).
결정 표시: 기현님이 정한 것만 "(기현님 날짜)", 나머지는 이 문서의 제안이고 28절 열린 결정에 모았다. 초안 2·3은 Fable 감수 두 번과 계약 v3를 반영했다(29절).

## 1. 목표와 하지 않는 것
목표(스위트 순서: 예쁘고, 힘 있고, 작고, 빠르게):
1. **첫 화면은 단순하게.** 달력 한 장과 "+ 일정". 반복·시간대·음력·링크는 시트의 "더보기" 안에.
2. **한 키로.** 보기, 앞뒤, 오늘, 새 일정, 고치기, 옮기기, 지우기, 되돌리기가 모두 한 글자.
3. **스위트와 맞물림.** Todo 마감이 달력에 보이고(계약 3절), 알림은 Clock이 울리고(계약 5·10.2절), 링크는 `glasslet:<app>/<id>` 하나.
4. **평문 데이터.** 일정은 표준 .ics 파일. Glasslet 없이 khal·Thunderbird·git·`cat`으로도 읽힌다.
5. **한국 달력.** 공휴일(대체공휴일 포함), 음력 날짜, 음력 생일 반복.

하지 않는 것:
- 네트워크(구글·CalDAV 동기화, 구독 URL). 계약 9절, 따로 결정. 폴더 동기화(Syncthing, git)는 된다(14절).
- 초대·참석자·회의실. 가져온 ATTENDEE는 보존만.
- 트레이 상주. 알림은 Clock 몫이라 Day는 필요할 때만 켠다(2절).
- 시간 단위 반복(`HOURLY` 이하), `BYSETPOS`, `BYHOUR` 만들기. 가져온 것은 읽기 전용 시리즈(16절).

## 2. 프로세스와 창 모델
- `glasslet-day` 한 프로세스, **주 창 하나**(GlassWindow: 제목 띠, ≡ 메뉴, 핀·최소화·닫기, 틴트·불투명도 막대). 아이콘 틴트 azalea(UX-GUIDELINES 4절, 기현님 결정).
- 닫기 = 종료. 상주하지 않는다. 알림은 day-core가 `reminders/day.json`에 쓰고 Clock이 울린다(18절).
- 단일 인스턴스: `instance::acquire`로 `<state>/day/instance.lock`. 두 번째 실행은 수신함에 `show`(또는 인자에 맞는 화면 명령)를 두고 끝난다. 수신함은 1초 mtime 확인.
- **데이터 폴더 찾기**는 day-core `paths::day_dir()` 한 함수: `GLASSLET_DAY_DIR` → CLI `--data-dir` 아래 `day/` → `~/.config/glasslet/day/settings.json`의 `data_dir` → `<data>/glasslet/day/`. `<state>`의 색인은 파일 안에 이 경로를 적고, 다르면 버리고 다시 만든다(창 상태는 이 검사에서 뺌, 계약 10.1). GUI·CLI·Clock·Todo 앱이 모두 이것을 부른다(같은 PC에서 같은 폴더).
- 자동 시작은 설정에 있지만 기본 끔(제안). 창 상태(위치·크기·핀·불투명도)는 `<state>/day/window.json`(기기마다, 계약 10.1), XWayland 위치 복원(`restore_place`).
- **위젯 창은 따로 만들지 않는다**(제안). Clock처럼 창을 좁히면(폭 520 px 미만) **오늘판**(3.5절). 창 하나라 위치·상태 기억, 고정 키, 수신함 길이 늘지 않는다.
- 기본 크기 약 760×580, 최소 약 340×420. 모든 창(주 창, 앞으로 생길 메뉴 창)의 winit 훅은 `OsModifiers::handle`을 가장 먼저 부른다.

## 3. 화면
보기는 **월(첫 화면) · 목록 · 오늘판**이 1차, **주 · 일**은 1.5차, 연은 2차(26절).
누를 수 있는 것은 모두 28 px 이상(계약 10.7, 접근성). 그보다 작아지는 곳은 표시만 하고 칸을 눌러 다룬다.

### 3.1 머리 줄(제목 띠 아래)
`‹` `오늘` `›` · 기간 이름("2026년 12월", 누르면 DatePicker) · 보기 칩 `월 주 일 목록`(고른 것이 보임) · `/` 검색 · `+ 일정` · 캘린더 버튼(6절).

### 3.2 월 보기
- 6×7 칸. 주 시작은 공통 `week_start`(shared.json). 앞뒤 달은 흐리게.
- 칸: 날짜 숫자(일요일·공휴일 `Look.danger-ink`, 토요일 파랑은 열린 결정 7), 음력 작은 글씨(7절), 공휴일 이름, 일정 칩(틴트 점 + 시각 + 제목, 종일·여러 날은 칸을 잇는 띠), 맨 아래 할일 동그라미 줄(8절), 넘치면 "+3". **칩과 동그라미는 표시만**(28 px보다 작음).
- **칸 클릭 = 고르기 + 그날 목록 팝업.** 팝업 줄은 28 px 이상: 일정(틴트 점·시각·제목, `⋯`), 할일(체크 동그라미 28 px, 제목), 맨 아래 "+ 이 날에 일정". 줄 클릭 고르기, 더블클릭·Enter 시트(할일은 Todo에서 열기), 오른쪽 클릭 메뉴. 같은 칸을 다시 누르면 닫히고, 다른 칸을 누르면 그 칸의 목록으로 바뀐다.
- 오늘은 틴트 원, 고른 칸은 테두리. 새 일정은 팝업의 "+ 이 날에 일정" 또는 `C`(빠른 만들기 카드, 빈 칸 클릭도 같다).
- 빈 달: 격자 아래 흐린 한 줄 "C를 눌러 일정 추가".

### 3.3 목록 보기(일정표)
- 오늘부터 날짜 머리로 묶은 줄(28 px 이상). 줄 = 틴트 점 · 시각(종일은 "종일") · 제목 · 캘린더 · 반복 표시. 할일 마감 줄은 동그라미로 시작.
- 아래로 내리면 한 달씩 더 펼친다. 지난 일정은 맨 위 "지난 일정 보기" 줄을 누르면 한 달씩 위로(스크롤 자리 고정, 22절 시험).
- 여러 개 고르기(Ctrl/Shift+클릭, `Shift+↑↓`, Ctrl+A)와 일괄 동작(지우기, 캘린더 옮기기, 내보내기)은 1.5차. 검색 결과도 이 보기.
- 비었으면 "다가오는 일정이 없어요" + `+ 일정` 버튼.

### 3.4 주·일 보기(1.5차)
- 위: 종일 띠(종일·여러 날, 공휴일, 날짜만 있는 할일). 아래: 시간 격자, 30분 칸 높이 최소 28 px(기본 32 px, `-` `=`·`Ctrl+휠`로 32/48/64). 처음엔 07:00 또는 지금 근처.
- 겹치는 일정은 옆으로 나눔. 지금 시각 선. 시각 있는 할일은 얇은 표식 + 동그라미(계약 3절).
- 끌기: 빈 격자 = 범위로 빠른 추가, 일정 = 옮기기, 아래 손잡이 = 길이. 손잡이는 아래 끝 기준 28 px 높이(반은 칩 밖), 56 px보다 짧은 일정은 고른 때만 보인다. 끌기의 대체는 9절.
- 일 보기는 한 열 + 오른쪽(좁으면 아래) 고른 일정 요약.

### 3.5 오늘판(좁은 창)
- 머리 줄은 `‹ 오늘 ›`와 `+`만. 본문: **지난 할일**(마감 지났고 안 끝난 것, 맨 위 묶음) · 오늘 · 내일 · 다음 7일. 키와 메뉴는 그대로. 핀을 켜면 바탕화면 일정판.

### 3.6 그 밖의 페이지(왼쪽 위 뒤로 화살표)
설정, 휴지통, 도움말(F1, 모든 단축키를 코드와 같은 표로), 충돌 정리(1.5차, 14.6).
설정: 언어 · 밝기 · 애니메이션 · **공통 줄**(주 시작 · 12/24시간 · 날짜 꼴: `shared.json`에 쓰고 Todo 설정에도 같은 줄) · 음력 표시(끔 / 1일·15일 / 매일) · 공휴일 · 할일 마감 보이기와 목록 거르기(계약 3절) · 기본 캘린더 · 기본 알림 · 기본 길이(1시간) · 데이터 폴더 · 자동 시작.

### 3.7 처음 켤 때
"내 일정"(azalea) 캘린더 하나를 만들고 월 보기 + 한 줄 안내("C 새 일정 · / 찾기 · ? 도움말"). 데이터 폴더에 이미 vdir 캘린더가 있으면 만들지 않고 그대로 읽는다(khal `color`는 6절대로 틴트로).

## 4. 빠른 추가
- `Q`(≡ 메뉴 "빠른 추가"): 머리 줄 아래 한 줄 입력. (`C`·`+` 버튼·빈 칸 클릭은 11절의 빠른 만들기 카드, GCAL-PARITY D1.) 고른 날(격자에서는 고른 시각)이 기본값 칩으로 붙는다(×로 뺌).
- 입력하는 동안 아래에 **해석 칩**: `[달력] 12/3(목) 15:00–16:00` `@업무` `#주간`. 제목 글자에서 해석된 부분은 밑줄(Slint에서 안 되면 칩만, 23절). 글자와 칩은 바로 바뀐다(움직임 없음).
- 해석: day-core `quick::parse(text, now, defaults)`, 계약 6절 스위트 공용 규칙. 날짜·시각 `parse_when`(쓴 범위와 `ambiguous`를 돌려줌), 길이·범위 `parse_span`(`1시간`, `3시~5시`, `12/24~12/26`; 사람이 넣는 끝은 **포함**, 저장은 배타, 계약 10.4), `@이름` = 캘린더(이름 앞부분·초성, 없으면 "새 캘린더 …" 칩, Enter 때 만듦), `#말` = 태그(`CATEGORIES`), 따옴표 안은 해석 안 함. 남은 글자 = 제목. `!`는 Todo 기호라 Day에서는 제목 글자.
- 모호한 말은 계약 10.4의 규칙 하나: 시만 있는 1~6시는 오후, 그 밖은 가장 가까운 앞날. 그 값을 쓰고 다른 후보를 칩으로(`↓`·`↑` 또는 클릭으로 바꿈).
- 잘못 읽었으면 칩의 ×(또는 칩 포커스 후 Backspace)로 그 조각을 제목 글자로 되돌린다.
- Enter 저장, 새 칩이 제자리에 나타남. `Ctrl+E` 또는 "자세히" = 같은 값으로 시트. Esc = 닫기, 쓰던 글은 다음에 열 때 그대로.
- 수신함 `new`는 값 채운 **일정 시트**를 연다(19절). CLI `day quick`도 같은 해석.

## 5. 일정 시트(편집기)
창 오른쪽에서 들어오는 시트(좁은 창에서는 전체). 위에서 아래로:
- **제목**(바로 포커스), **종일** 스위치.
- **시작**: 날짜(DatePicker) + 시각(TimeKeypad, `1430`). **끝**: 시각 또는 길이 칩 `30분 1시간 2시간`. 종일이면 날짜(포함으로 보임).
- **캘린더**: 틴트 칩 줄. 캘린더가 하나면 숨김.
- **반복**: 요약 한 줄("매주 화·목", "음력 매년 3.15"). 누르면 공용 반복 시트(Clock과 같은 부품·문구). 음력 생일은 시트의 음력 항목, 윤달 기본 "평달만"(Clock 결정 6과 같은 제안).
- **알림**: 칩 `없음 · 정시 · 10분 전 · 1시간 전 · 하루 전 9시`, 여러 개. 더보기는 공용 입력(`-2d@20:00`). 저장은 상대값. Clock이 꺼져 있으면 칩 아래 "Clock이 꺼져 있어 울리지 않아요 · 켜기"(`instance::running`).
- **더보기**(접힘): 시간대(기본 시스템, 다르면 두 시각), 장소, 메모, 태그, 링크(메모·할일 고르기, `glasslet:` 붙여넣기, 칩, 사라진 대상은 흐린 "찾을 수 없음"), **할일로**(8절), 복제, 내보내기, 휴지통으로.
- **저장은 바로**(계약 1·10.7절): 칸을 떠날 때와 입력이 멈추고 500 ms 뒤 day-core로 쓴다. 공용 시트(날짜·시각·반복·알림)는 고르면 바로 반영. Esc·바깥 클릭·제목 띠는 닫기만. 되돌리기는 토스트와 `U`. 새 일정은 처음 무언가를 고친 때 만들어지고, 아무것도 안 바꾸고 닫으면 만들지 않는다.
- **반복 회차**를 고치면 저장을 미루고 시트 위에 범위 줄: **이번만**(기본, Enter) · 모든 회차 · 이후 모두(1.5차). 범위를 고르기 전에는 포커스를 잃거나 바깥을 눌러도 시트가 열린 채 남는다("범위를 고르면 저장"). 창을 닫으려 하면 한 번 묻는다.
- 쓰기 충돌(14.5)이면 시트 위에 "바깥에서 바뀜: 바깥 것 보기 / 내 것으로 덮기". 저장 실패면 "저장 안 됨 · 다시 시도"(계약 10.1).
- 가져온 읽기 전용 반복은 반복 줄이 잠겨 보이고 이번만 고치기만 된다.

## 6. 캘린더(= 틴트)
- 캘린더 = 데이터 폴더의 하위 폴더 하나 = 틴트 하나(스위트 여섯, 계약 9절). **폴더 이름은 바뀌지 않는 id**: 새로 만들면 `cal-` + ULID 앞 8자. 이미 있던 폴더(khal 등)는 그 이름이 id(우리가 이름을 바꾸지 않음).
- **보이는 이름**은 `.glasslet/calendar.json`의 `name`(+ vdir `displayname` 파일도 씀). 이름 바꾸기는 이 두 파일만 고친다. 그래서 동기화·Windows 금지 문자·이름 바꾸기에 경로가 흔들리지 않는다.
- JSON과 core 밖으로는 `cal: {id, name}`(Todo의 `list: {id, name}`과 같은 꼴).
- khal `color` 파일(`#rrggbb`)은 색상(hue)이 가장 가까운 틴트로 읽고 `calendar.json`에 적는다. `color` 파일은 사용자가 틴트를 바꿀 때만 그 틴트의 색으로 다시 쓴다.
- 패널(`B`): 줄 = 틴트 점 · 이름 · 눈. 눈 클릭·`Space` 보이기 토글, 줄 클릭 고르기, 더블클릭·F2 이름, `O`·오른쪽 클릭 메뉴(틴트 · 이름 · 기본으로 · 내보내기 · 휴지통으로(일정 수를 묻는 확인)).
- 보이기/숨기기는 이 PC 설정. 고정 줄 둘: "공휴일", "할일 마감".

## 7. 공휴일과 음력 표시
- 공휴일: `Holidays::builtin()` + Clock의 `<data>/glasslet/clock/holidays.json`(읽기만). 날짜 표시다: `Look.danger-ink` 숫자 + 이름, 종일 띠에 흐린 띠.
- 음력: `lunar::to_lunar`. "1일·15일"(제안 기본)이면 초하루·보름·윤달 시작만, "매일"이면 칸마다 `10.12`. 표 범위 1900~2050 밖은 안 보인다.
- 음력 반복은 2050년까지만 생긴다. 시트에 "2050년까지 계산됨".
- 문구는 cal-core `Rule::describe`와 `phrase::relative`.

## 8. 할일 마감(계약 3·4절)
- `todo_core::due_between(from, to)`를 보이는 기간이 바뀔 때만. 끝난 것도 `done`과 함께 온다(계약 10.6). 일정과 다른 모양(동그라미, 틴트는 목록 틴트), 끝난 것은 흐리게.
- 할일 시각은 떠 있는 벽시계(계약 10.4)라 그대로 현지 시각으로 그린다.
- 체크: 그날 목록 팝업·목록 보기·오늘판의 동그라미, `Space`. Todo가 켜져 있어도 **todo-core 직접**(계약 1절). 반복 할일은 열린 회차 하나만. 더블클릭·Enter = `glasslet:todo/<id>` 열기.
- **할일로**: 앱 crate `glasslet-day`가 todo-core `create`를 부른다(마감 = 일정 시작, 링크 = 이 일정, 반복이면 회차 id). **링크는 새로 만든 할일에만** 저장하고 일정 파일은 고치지 않는다(계약 v3). 일정 쪽 칩은 `todo_core::links_to(day/<id>)`로 계산. day 잠금을 놓은 뒤 부른다(한 번에 잠금 하나).
- Todo의 "시간 잡기"는 day-core `create`로 링크 든 새 일정을 만든다. Day는 그 링크를 그대로 칩으로, 할일 쪽은 `day_core::links_to`.
- day-core는 todo-core에 기대지 않는다. 둘 다 쓰는 것은 앱 crate·CLI·Clock. todo-core가 아직 없으면 빈 결과(기능 플래그).

## 9. 키보드(한 키, 많아야 두 키, 세 키 없음)
입력칸에 포커스가 있으면 한 글자 단축키는 꺼진다. 계약 10.7 공통 키를 따른다. **구글 캘린더(웹)의 키가 이긴다**(GCAL-PARITY C, 2026-12-06). 표는 도움말(F1·`?`, `main.rs` `HELP_KEYS`)과 같고, 시험 `help_keys_are_wired`가 표의 키마다 코드를 확인한다.

| 키 | 동작 |
|---|---|
| `1`·`D` `2`·`W` `3`·`M` `4`·`X` `5`·`A` | 일 · 주 · 월 · 4일 · 목록 |
| `T` | 오늘로 |
| `K` `P` · `J` `N` | 이전 · 다음 기간(`,` `.` `PgUp` `PgDn`도) |
| `←` `→` `↑` `↓` | 고르기 이동: 월은 하루·한 주, 목록·팝업은 줄, 격자는 하루·30분 |
| `Alt+화살표` | 고른 일정 옮기기: 월 ←→ 하루·↑↓ 한 주 |
| `V` | **옮기기 모드**: 화살표가 고른 일정을 옮기고 Enter 확정, Esc 취소(수정 키 없이 여러 번). 끌기의 대체 길 |
| `[` `]` | 고른 일정 길이 30분 줄이기·늘리기(종일은 하루). 끌기의 대체 길 |
| `Enter` | 연다: 칸 → 그날 목록 팝업, 일정 → 시트, 할일 → Todo |
| `C` | **새 일정**: 고른 날·칸에 빠른 만들기 카드(11절) |
| `Q` | 빠른 추가 줄(4절, 자연어) |
| `E` · `Ctrl+E` | 고른 일정 시트(카드가 열려 있으면 그 일정). 시트에서 `Ctrl+S` = 저장하고 닫기 |
| `O`, 메뉴 키 | 고른 것의 `⋯` 메뉴(메뉴에만 있는 동작이 없게) |
| `Space` | 고른 할일 완료 토글 · 패널에서는 보이기 |
| `Delete` · `Backspace` | 휴지통(반복 회차면 범위 묻기) |
| `Z` · `U` · `Ctrl+Z` / `Ctrl+Y` | 되돌리기 / 다시 |
| `G` | 날짜로 가기(DatePicker; 안의 `T` `M` `W` `0`은 부품 키) |
| `/` | 검색 |
| `B` · `L` · `H` · `I` | 캘린더 패널 · 음력 표시 돌리기 · 공휴일 · 할일 마감 |
| `+` | 캘린더 추가(패널이 열리고 "새 캘린더 · 계정 추가(설정)" 메뉴) |
| `-` `=` | 격자 시간 칸 낮게 · 높게(8px씩, 32~120px, 설정 `hourH`) |
| `R` · `F5` | 지금 동기화(+ 다시 그리기) |
| `Ctrl+C` `Ctrl+V` | 일정 복사 · 고른 날에 붙여넣기 |
| `?` · `F1` · `S` · `Ctrl+,` · `Alt+D` | 도움말 · 설정 · 밝기 |
| `F2` | 캘린더 이름 |
| `F11` | 전체 화면 |
| `Esc` | 맨 위 하나만: 끌기(제자리로) → 옮기기 모드 → 카드 → 팝업 → 입력 → 시트 → 페이지 → 선택 |
| `Tab` | 모든 버튼에 포커스(링 보임) |
| `Y` · `F` | 비움(연 보기 자리 · 전체 화면은 `F11`) |
- 걸린 수정 키는 한 번에 풀리므로(고정 키) 여러 번 옮기기는 `V` 또는 `E`가 주 길이고 `Alt+화살표`는 보조. 두 키 조합은 `OsModifiers`로 걸린 키에서도 된다(`wtype -M`).
- 바뀐 것(2026-12-06): 새 일정 `N`→`C`(빠른 추가 줄은 `Q`), 캘린더 패널 `C`→`B`, 할일 마감 `K`→`I`, 격자 높이 `Z`(계획만)→`-` `=`, `+`는 빠른 추가 → 캘린더 추가.

## 10. 마우스(구글 캘린더처럼, GCAL-PARITY A.2·B.2)
- **빈 칸 클릭 = 빠른 만들기 카드**(격자: 그 30분 칸, 월·종일 띠: 그날 종일). 카드: 제목 칸 · 시각 줄 · 캘린더 칩 · "옵션 더보기"(같은 값으로 시트) · 저장 · ×.
- **일정 클릭 = 자세히 카드**(제목 · 시각 · 캘린더 · 장소 · 참석자(읽기만) · 연필=시트 · 휴지통 · `⋯` 메뉴(색·캘린더 옮기기 등) · ×). 더블클릭은 시트 그대로.
- **끌기**(로직은 day-core `drag`, `.slint`는 좌표만 넘김): 손 떨림 문턱 6px(Memo `b4ae6dd`), 그 안의 흔들림은 클릭.
  - 빈 격자를 세로로 끌기 = 15분 맞춤 범위의 유령 블록 → 놓으면 그 범위로 카드.
  - 일정 몸통 끌기 = 옮기기(세로 15분, 가로 날). 아래 가장자리(8px 손잡이) = 길이(15분 맞춤, 최소 15분).
  - 종일 띠: 빈 곳 가로 끌기 = 여러 날 종일 카드, 칩 끌기 = 날 옮기기.
  - 월: 칸을 가로질러 끌기 = 여러 날 종일 카드, 칩 끌기 = 다른 날로 옮기기. 날짜 숫자 클릭 = 일 보기, `+N` 클릭 = 그날 목록.
  - 놓으면 저장 + "되돌리기" 토스트, `Esc`는 끄는 중이면 제자리로. 반복 회차는 `V`와 같은 길(이 회차만).
  - 끌 수 없는 날을 위해 `V` · `E` · `[` `]` · `Alt+화살표`는 그대로(같은 core 함수).
- 오른쪽 클릭은 칸·팝업 줄·목록 줄·캘린더 줄 모두에 공용 글래스 메뉴, 내용은 `O`·`⋯` 메뉴와 같다.
- 휠: 목록·격자는 스크롤. 빈 글래스·제목 띠 끌기는 창 이동. 아이콘 버튼은 풍선 도움말.

## 11. 빠져나오기
모든 팝업: 바깥 클릭(아래를 누르지 않음), **제목 띠 클릭**(`TitleBar.dismiss`), 포커스 잃음, 연 버튼 다시 누름, Esc. 한 번에 팝업 하나. 예외는 범위를 기다리는 시트(5절).

| 팝업·화면 | 닫기 길 외에 | 닫을 때 |
|---|---|---|
| 그날 목록 팝업 | 다른 칸 클릭은 그 칸으로 | 고른 칸 유지 |
| 빠른 만들기 카드 | Enter 저장, "옵션 더보기" 시트로, ×, 바깥 클릭 | 저장 안 한 제목은 버림 |
| 자세히 카드 | 연필·`E` 시트로, 휴지통, ×, 바깥 클릭 | 고른 일정 유지 |
| 빠른 추가 줄 | Enter 저장, `Ctrl+E` 시트로 | 쓰던 글 남김 |
| 일정 시트 | × 버튼, 제목 띠, Esc | 이미 저장됨, 되돌리기 토스트 |
| 반복 범위 줄 | 이번만(기본)·모두 | 첫 Esc는 범위 줄만 닫고 시트로(쓴 글 그대로, 저장 대기), 그다음 Esc는 고친 것을 버리고 닫기("되돌리기" 토스트·`U`로 되살림) |
| 옮기기 모드 | Enter 확정 | Esc 제자리로 |
| DatePicker·TimeKeypad·반복·알림 시트 | 고르면 바로 반영 | `U`로 되돌림 |
| 캘린더 패널 | `B`, 버튼 | 상태 기억 |
| 검색 | 첫 Esc 비우기, 두 번째 닫기 | 보기는 검색 전으로 |
| 메뉴 | ↑↓ Enter | |
| 설정·휴지통·도움말·충돌 정리 | 뒤로 화살표, Esc | 온 곳으로 |
| 확인창 | 취소 기본, Enter = 보이는 기본값 | 빨간 "예"는 영구 삭제만 |

## 12. 움직임(UX 9절 토큰만, ms 숫자 없음)
| 동작·상태 | 움직임 |
|---|---|
| 보기 바꾸기 | 앞 것 페이드 아웃, 새 것 페이드 + `4px*Motion.shift`, `Motion.move` `Ease.out` |
| 이전·다음 기간, 오늘로 | 내용은 바로 바뀌고 격자만 방향 쪽 `16px*Motion.shift` 미끄러짐 + 페이드, `Motion.move`. 연달아 누르면 지금 자리에서 새 목표로 |
| 고른 칸·줄 테두리 | `Motion.hover` |
| 칩·줄 호버 / 누름 | `Motion.hover` / `Motion.press` |
| 그날 목록 팝업, 빠른 추가·검색 줄 | opacity + `-6px*Motion.shift`, `Motion.pop` |
| 해석 칩·검색 결과 | 바로(처음 나타날 때만 `Motion.pop` 페이드) |
| 일정 시트 | 오른쪽에서 `Motion.move` `Ease.out`, 덮개 `Motion.pop`. 닫히는 동안 클릭 안 받음 |
| 메뉴·풍선·토스트·확인창·공용 시트 | `Motion.pop`, 4~8px 미끄러짐 |
| 캘린더 패널 | 폭 `Motion.move` `Ease.both` |
| 숨기기·보이기·토글 | 그 칩들 opacity `Motion.pop` |
| 새·옮긴 일정, 옮기기 모드 한 걸음 | 새 자리로 `Motion.hover` `Ease.out`(튀지 않음) |
| 끌기 | 끄는 동안 바로 따라감, 놓으면 칸 맞춤 `Motion.hover` |
| 할일 체크 | 동그라미 채움 `Motion.press`, 제목 흐려짐 `Motion.hover` |
| 오늘판으로 좁아짐 | 창 크기 조절 중 움직임 없음 |
| 틴트·밝기 | `Motion.calm` |
- 나타나는 것(배지 "+3", 빈 화면 안내, 저장 안 됨 표시)은 늘 만들어 두고 opacity로.
- 설정 "애니메이션" 끔 = 모든 토큰 0. 시스템 움직임 줄이기 = `move`·`shift`만 0. 시험 `GLASSLET_SYSTEM_MOTION=reduce|full`.

## 13. 밝기·틴트·글래스
- 밝기는 Day만의 값(`day/look`), 자동·라이트·다크, `Alt+D`. 라이트는 종이 색(`Look.paper`), 빛 번짐 없음.
- 색은 `Look`과 `Tints.all`에서만. 일정 칩은 캘린더 틴트의 `with-alpha` 채움 + 진한 점, 할일은 테두리 동그라미. 공휴일·일요일은 `Look.danger-ink`. 토요일 파랑은 새 토큰이 필요해 열린 결정 7.
- 창 틴트(GlassBar)와 캘린더 틴트는 따로. 낮은 불투명도에서 글자 뒤 `Look.plate`. 격자 선·지금 선·고른 칸은 `Look.fg.with-alpha(…)`. 두 모드를 `GLASSLET_SYSTEM_LOOK=light|dark`로 본다.

## 14. 데이터 모델과 저장 형식
### 14.1 결정: vdir(캘린더 = 폴더, 일정 = .ics 파일 하나) (제안)
| 기준 | 캘린더당 .ics 하나 | JSON + 가져오기·내보내기 | **vdir(일정당 .ics)** |
|---|---|---|---|
| 동기화 충돌 | 충돌 사본이 캘린더 전체 | 전체 파일 | 일정 하나 단위 |
| git diff | 큰 덩이 | 읽기 쉬움 | 일정마다 작은 파일 |
| 다른 앱 | 열림 | 내보내기 필요 | khal·vdirsyncer가 그대로(나중 동기화 길) |
| 반복 예외 | 같은 파일 | 직접 설계 | RFC 그대로 같은 파일 안 |
| 비용 | 파서, 큰 파일 다시 쓰기 | 형식 둘 | 파서, 파일 수천 개 훑기(22절) |
Memo의 "메모 하나 = 파일 하나"와 같은 생각이고 계약 2절 "id = UID", `X-GLASSLET-LINK`와 맞는다.

### 14.2 폴더
```
<data>/glasslet/day/             # 2절 day_dir(), 동기화돼도 됨
  .glasslet/day.json             # {"v":1,"default":"cal-01jx8y2k"} 형식 버전의 집
  .glasslet/trash/<캘린더 id>/…ics # 지운 시각은 파일 안 X-GLASSLET-DELETED
  cal-01jx8y2k/                  # 캘린더 = 폴더(바뀌지 않는 id)
    .glasslet/calendar.json      # {"v":1,"name":"내 일정","tint":"azalea","order":0}
    displayname  color           # vdir 관례(khal용)
    01JX8Y…Q.ics                 # 일정 하나 = 파일 하나
<state>/day/                     # 이 PC만: lock, instance.lock, inbox/, index.json, window.json
```
- 파일 이름은 만들 때의 안전한 이름(새 것은 ULID, 가져온 것은 UID를 쓸 수 있는 글자로). 진짜 id는 파일 안 UID.
- 설정(이 PC): `~/.config/glasslet/day/settings.json`(보기, 숨긴 캘린더, 표시, `data_dir`). 창 상태는 `<state>/day/window.json`(데이터 폴더 경로 검사에서 뺌).

### 14.3 일정 파일
```
BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//Glasslet//Day 0.1//KO
BEGIN:VEVENT
UID:01JX8Y…Q
DTSTAMP:20261202T051500Z
LAST-MODIFIED:20261202T051500Z
SEQUENCE:3
X-GLASSLET-V:1
SUMMARY:팀 회의
DTSTART;TZID=Asia/Seoul:20261203T150000
DTEND;TZID=Asia/Seoul:20261203T160000
RRULE:FREQ=WEEKLY;BYDAY=TH;UNTIL=20270325T060000Z
EXDATE;TZID=Asia/Seoul:20261224T150000
CATEGORIES:주간
X-GLASSLET-LINK:glasslet:todo/01JX7…
BEGIN:VALARM
ACTION:DISPLAY
TRIGGER:-PT10M
END:VALARM
END:VEVENT
BEGIN:VEVENT                       # 회차 덮어쓰기는 같은 파일 안
UID:01JX8Y…Q
RECURRENCE-ID;TZID=Asia/Seoul:20261217T150000
DTSTART;TZID=Asia/Seoul:20261217T170000
…
END:VEVENT
END:VCALENDAR
```
- 형식 버전: 일정마다 `X-GLASSLET-V:1`, 폴더 `day.json`의 `v`. `VERSION:2.0`은 iCalendar 버전일 뿐. 버전 없는 파일은 v1로 읽는다.
- 로컬에서 고칠 때마다 `SEQUENCE`를 1 올리고 `LAST-MODIFIED`를 지금으로(옛 파일을 다시 가져와도 덮지 않게, 17절).
- TZID 일정의 `UNTIL`은 UTC(`Z`), 종일은 DATE(RFC 5545).
- **음력 반복**: `RRULE` 없이 `DTSTART` + 2050년까지 양력 `RDATE` + `X-GLASSLET-LUNAR:3-15;LEAP=normal`. Glasslet은 LUNAR로 계산하고 RDATE는 다른 앱용, 고칠 때 다시 쓴다.
- 종일 알림: `TRIGGER:-PT15H` + `X-GLASSLET-REMIND:-1d@09:00`(뜻 보존). `ACTION:DISPLAY`가 아닌 VALARM(AUDIO, EMAIL)은 알림으로 쓰지 않고 원문 그대로 보존.
- 모르는 속성·구성요소(ATTENDEE, VTODO, X-…)는 **원문 줄 그대로**. 고치지 않은 파일은 다시 쓰지 않는다. 고친 파일은 아는 속성만 새로 쓰고 모르는 줄은 원래 순서로. 접힌 줄·CRLF/LF를 읽고 CRLF로 쓴다.

### 14.4 core 모델
`Event {id, cal, title, all_day, start, end, tz, rule, lunar, rdates, exdates, overrides: Map<rid, Override>, reminders, tags, location, note, links, seq, extra_lines, file, seen: (mtime, size, hash)}`. `Occurrence {id: "uid@rid", series, start, end, …}`. 시각은 jiff, 반복은 cal-core `Rule`(날짜) + 벽시계 시각. id 나누기는 `id::split` 한 곳(계약 2절: 마지막 `@`, 오른쪽이 날짜로 읽힐 때만).

### 14.5 쓰기와 충돌(계약 10.1)
- 쓰기는 day-core만. **잠금 `<state>/day/lock`**(동기화 폴더 밖)을 잡은 뒤 **그 파일을 다시 읽고**, 고칠 때 본 `(mtime, 크기, 해시)`와 같을 때만 고쳐서 `write_atomic`. 다르면 덮지 않고 충돌 길: 바뀐 속성이 겹치지 않으면 속성 단위로 합쳐 쓰고, 겹치면 시트에 "바깥에서 바뀜"(5절). 500 ms 자동 저장과 1초 감시가 어긋나도 이 확인이 지킨다.
- 쓰기마다 같은 잠금 안에서 `reminders::sync()`(18절). 한 번에 잠금 하나: todo-core를 부를 때는 day 잠금을 놓은 뒤.
- 잠금 실패(2초)·디스크 가득·읽기 전용: 편집은 메모리에, "저장 안 됨"과 지수 대기 재시도, 창 닫을 때 경고. CLI는 종료 1.
- **읽기는 쓰지 않는다.** 읽다가 찾은 문제(중복, 낡은 RDATE, 30일 지난 휴지통)는 표시만, 다음 사용자 쓰기 때 반영.
- 감시: 캘린더 폴더 mtime 1초 확인 + 창이 포커스를 얻을 때 전체 stat 한 번. 바뀐 파일만 다시 읽고 id로 합친다.
- **밖에서 바뀐 뒤 되돌리기**: 실행 취소 기록은 "그때의 파일 내용 + 본 해시"를 가진다. 되돌릴 때 지금 해시가 다르면 되돌리지 않고 "바깥에서 바뀌어 되돌릴 수 없어요" 토스트.

### 14.6 기기 사이 충돌 사본(1차부터 알림)
- `*.sync-conflict-*.ics`, `(conflicted copy)`, OneDrive `-PC이름`, 한 캘린더 안의 같은 UID 두 파일을 감지해 칩에 "충돌", 토스트, `day doctor`. 조용히 무시하지 않는다.
- 이벤트는 (캘린더, UID)로 식별한다. 같은 UID가 다른 캘린더에 있으면 별개의 이벤트다(구글은 초대·복사된 일정에 들어 있는 캘린더마다 같은 iCalUID를 준다). 앱·CLI의 키는 `<캘린더 id>/<UID>[@rid]`, UID가 한 캘린더에만 있으면 UID만으로도 된다. 여러 캘린더에 있는 UID를 캘린더 없이 바꾸려 하면 거부하고 후보 키를 보인다. 앱 사이 링크(`glasslet:day/<UID>`)는 UID만 쓴다. 같은 UID가 이미 있는 캘린더로 옮기거나 되살리기는 거부한다.
- 1차: 고친 시각이 늦은 것을 보이고, 일정 `⋯` "이쪽 남기기"로 다른 쪽을 휴지통에. 1.5차: 충돌 정리 페이지(나란히 보고 고르기).

### 14.7 휴지통
- 일정 지우기 = 파일에 `X-GLASSLET-DELETED:<UTC>`를 넣어 `.glasslet/trash/<캘린더 id>/`로 옮김(색인 파일 없음). 30일 보관, 다음 사용자 쓰기 때 비움. 되돌리기 토스트·`U`, 휴지통 페이지에서 되돌리기·영구 삭제(확인).
- 회차 하나 지우기 = EXDATE, "모두" = 파일째 휴지통, "이후 모두" = UNTIL.
- 캘린더 지우기 = 폴더째 `trash/`로(폴더의 `calendar.json`에 지운 시각). 사라진 링크는 상대 쪽에서 흐린 "찾을 수 없음", 되돌리면 살아난다.

## 15. 시간 의미
- `jiff`(clock-core와 같은 기능 묶음). 시각 있는 일정은 `TZID` + 벽시계 시각, 표시는 시스템 시간대로(시트에 원래 시간대). UTC(`Z`)는 UTC로, floating은 floating으로 둔다.
- 종일: `DTSTART;VALUE=DATE`, `DTEND` 배타. 사람이 넣는 끝은 포함, 저장·`--json`은 배타, 바꾸는 곳은 core 한 함수(계약 10.4).
- 서머타임: jiff `Disambiguation::Compatible`. 반복은 벽시계 시각을 지킨다.
- 회차 id `uid@YYYY-MM-DDTHH:MM`(시리즈 시작 시간대의 벽시계), 종일 `uid@YYYY-MM-DD`.
- **자정과 시간대 바뀜**: 다음 현지 자정에 타이머로 오늘 표시·오늘판·지난 할일을 다시 계산. 1분마다(그리고 포커스·절전 복귀 때) 시스템 시간대 이름을 보고 바뀌었으면 `jiff::tz::db().reset()` 후 다시 그림.

## 16. 반복 예외와 고치기 범위
- **이번만**: 덮어쓰기 VEVENT(RECURRENCE-ID). 지우기는 EXDATE.
- **모든 회차**: 시리즈를 고친다.
  - 시작을 옮기면 덮어쓰기의 RECURRENCE-ID와 EXDATE도 같은 만큼 옮긴다. 요일이 바뀌면 `BYDAY`도 같은 칸만큼 옮겨 쓴다(화·목 → 수·금). `BYMONTHDAY`도 같다.
  - 종일 ↔ 시각 있음을 바꾸면 RECURRENCE-ID·EXDATE를 그 꼴로 다시 쓴다(종일은 `VALUE=DATE`).
  - 반복 규칙을 바꾸면 덮어쓰기를 버릴지 묻는다(기본 유지, 맞는 회차가 없는 것은 단독 일정으로).
- **이후 모두**(1.5차): 원래 시리즈에 `UNTIL`(그 회차 전, UTC), 나머지는 새 UID 일정 + `RELATED-TO;RELTYPE=X-GLASSLET-SPLIT:<원래 UID>`, 그 뒤 덮어쓰기·EXDATE를 옮김. COUNT는 앞뒤로 나눠 셈.
- cal-core에 없는 규칙(`BYHOUR`, `BYSETPOS`, `HOURLY`, `BYWEEKNO`)은 **읽기 전용 시리즈**: 원문 보존, 아는 만큼 펼침(모르면 첫 회차만), 이번만 고치기·지우기만.
- **회차 id가 움직일 때**: 모르는 rid는 (1) 나눈 사슬(`X-GLASSLET-SPLIT`)에서 그 날짜를 가진 쪽, (2) 같은 날의 회차, (3) 시리즈 순으로 찾는다. 링크를 고쳐 쓰지 않는다.
- 실행 취소: 고치기 하나(여러 파일) = 한 단계, 메모리에만.

## 17. .ics 가져오기·내보내기(1차: CLI `day import`, IANA TZID만 / 1.5차: GUI·내보내기·외부 VTIMEZONE)
- 가져오기(≡ 메뉴, CLI, 파일 끌어놓기는 23절 시험 뒤): VEVENT만. 캘린더 고르기 또는 새로.
- 같은 UID(또는 `X-GLASSLET-ORIG-UID`)가 있으면 `SEQUENCE`, 같으면 `LAST-MODIFIED`가 큰 쪽을 남긴다. 로컬 편집이 SEQUENCE를 올리므로 옛 파일이 덮지 못한다. `--dry-run`이 같은 요약.
- **새 id를 주는 UID**: `valid_open` 실패(비었음, 512자 초과, 제어 문자, `/`·`\` 시작, `X:` 드라이브, `..`) 또는 마지막 `@` 뒤가 날짜로 읽히는 것. 원래 값은 `X-GLASSLET-ORIG-UID`, 내보낼 때 되돌림.
- VTIMEZONE: IANA 이름이면 그대로. 아니면 1.5차에서 오프셋 규칙으로 맞는 IANA를 찾고, 실패하면 UTC로 바꾸고 원문 보존. 1차 CLI는 IANA가 아닌 TZID를 바로 UTC로 바꾸고 수를 알려 준다.
- VALARM `DISPLAY` → 알림, 나머지는 보존. VTODO는 건너뛰고 수를 알려 줌(2차: Todo로).
- 내보내기: 캘린더 또는 고른 일정을 .ics 한 파일로(`paths::export_dir()` 또는 `-o`). 음력은 RDATE(2050까지). VTIMEZONE은 넣지 않음(IANA TZID만), 엄격한 것은 2차.

## 18. 알림(Clock이 울린다, 계약 5·10.2절)
- 저장은 일정의 VALARM(상대값). `reminders/day.json`에는 절대 시각만. 쓰는 코드는 **day-core `reminders::sync()` 하나**.
- 부르는 때: 일정을 쓸 때마다(GUI·CLI·Todo의 "시간 잡기", 같은 잠금 안), Day가 켜질 때, **Clock이 그 회차의 최종 ack를 쓴 뒤와 하루 한 번**(Clock은 day-core를 링크).
- 쓰는 것: 일정 × 알림마다 **다음 회차** + **끝나지 않은 지난 항목**. 지난 항목은 (1) 그 회차가 아직 열려 있고(안 지움·안 옮김) 알림 값이 그대로, (2) `at`+24시간 안이면 ack와 상관없이 남긴다(계약 10.2, acks는 읽지 않음: 키가 살아 있어야 Clock이 닫음·다시 알림 ack를 지우지 않는다). 그래서 다시 알림·놓친 알람 표시가 sync로 지워지지 않는다. 출력은 정렬해 결정적, 내용이 같으면 쓰지 않는다. 자기 `day.json`의 동기화 충돌 사본은 지운다.
- 항목 id `<uid>@<rid>#-10m`(회차 + 상대값, 순번 없음). `open.id` = `<uid>@<rid>`(계약 5절), `open {"app":"day","id":"<uid>@<rid>"}`, `actions ["open"]`, note = 시각·장소 한 줄.
- 항목에 `rrule`은 넣지 않는다(계약 5·10.2). 반복이 이어지는 것은 Clock이 부르는 sync 덕분이다.
- 울림 창 "열기" → Day 수신함 `open`(꺼져 있으면 `glasslet-day --open -- <id>`) → 그 날로 가서 시트를 연다.

## 19. 수신함·열기·링크
- **수신함은 화면 일만**(계약 1·7절). 데이터 변경은 받지 않는다: 다른 앱·CLI·Clock은 day-core로 직접 쓰고 Day는 1초 감시로 다시 읽는다.
- 명령: 공통 `show` · `open` · `quit`, Day `new {at, end|for, all_day, cal, title}`(값 채운 시트를 열 뿐, Enter·"만들기"·첫 고침 때 만들어짐, `end`는 포함), `goto {date}`.
- `open`의 id: `uid`이면 다음(없으면 마지막) 회차, `uid@rid`면 그 회차(못 찾으면 16절 순서). 없으면 "찾을 수 없음" 토스트(휴지통에 있으면 "되돌리기" 버튼).
- 실행 인자 `--open -- <id>`, `--goto DATE`, `--new [TEXT]`은 수신함 명령으로 바꿔 같은 길. 모르는 명령은 무시하고 로그.
- 링크는 `X-GLASSLET-LINK`(URI 꼴), **한쪽에만** 저장: 서로 만들기면 새로 만든 항목, 사용자가 직접 붙이면 붙인 항목(계약 2절). 역방향은 `todo_core::links_to`, 다른 앱을 위해 `day_core::links_to(app, id)`을 낸다(색인 요약의 `links`로 찾아 파일 5,000개를 훑지 않음). Memo가 이름을 바꾸면 `day_core::relink(old, new)`를 부른다(계약 10.5, 같은 잠금 규칙으로 해당 일정만 다시 씀).

## 20. CLI: `glasslet-cli day`, `glasslet-cli agenda`
공통(계약 8·10.6절): `--json`(`{"v":1,…}`), `--config-dir`, `--data-dir`(루트), `GLASSLET_DAY_DIR`, 표준입력, 종료 0 / 1 / 2(잘못된 사용법)만. 모호한 날짜는 10.4 기본값 + stderr 경고, `--strict`면 종료 2와 후보. Day가 켜져 있을 필요 없음. id는 앞부분만 써도 됨(겹치면 2). `--to`는 기간 끝(종일은 포함)에만.
```
day ls [--today|--week|--month|--from WHEN --to WHEN] [--cal C]... [--search Q] [--tag T] [--series]
day show ID[@회차]
day add "제목" --at WHEN [--for 1h|--to WHEN] [--all-day] [--cal C] [--tz ZONE]
       [--days mon-fri|--every 2w|--monthly 15|last|"3rd tue"|--yearly 03-15|--lunar 03-15 [--leap both]|--rrule R]
       [--until WHEN|--count N] [--remind -10m]... [--where L] [--note T|-] [--tag T]... [--link glasslet:todo/ID]... [--dry-run]
day quick "내일 3시 회의 1시간 @업무 #주간" [--dry-run]    빠른 추가와 같은 해석, --json은 조각별 칩
day edit ID[@회차] [add 옵션] [--scope this|all|following]
day mv ID[@회차] --at WHEN [--scope …]
day rm ID[@회차]... [--scope …] | day restore ID... | day rm ID --purge | day trash ls(1.5차)
day skip ID@회차 | day next ID [--count 5] | day todo ID[@회차] | day open ID
day cal ls | cal add NAME [--tint T] | cal rename C NAME | cal tint C T | cal rm C
day import FILE.ics|- [--cal C] [--dry-run](1차, 17절) | day export(1.5차) [--cal C]... [--from --to] [-o FILE]
day doctor                                     충돌, 읽을 수 없는 파일, day.json, 경로(1차) | day conflicts [--keep FILE](1.5차)
agenda [--today|--week|--from --to] [--holidays] [--json]   일정 + 할일 마감(+ 공휴일), 섞어 보기는 이것만
```
- `C`는 캘린더 id 또는 이름(앞부분). 반복 옵션 이름과 뜻은 `clock alarm add`와 같다(해석 함수를 cal-core로 옮김). `add`·`edit`은 "12/3(목) 15:00–16:00 팀 회의 (01JX8Y)"를 출력.
```json
{"v":1,"id":"01JX8Y…Q","title":"팀 회의","cal":{"id":"cal-01jx8y2k","name":"업무"},"tint":"ocean","all_day":false,
 "start":"2026-12-03T15:00:00+09:00","end":"2026-12-03T16:00:00+09:00","tz":"Asia/Seoul",
 "rrule":"FREQ=WEEKLY;BYDAY=TH","repeat":"매주 목요일","lunar":null,"exdates":["2026-12-24T15:00"],
 "reminders":["-10m"],"tags":["주간"],"location":"3층","note":"안건…","links":[{"app":"todo","id":"01JX7…"}],"read_only_rule":false}
```
`ls`(회차)와 `agenda`:
```json
{"v":1,"items":[
 {"kind":"event","id":"01JX8Y…Q@2026-12-03T15:00","series":"01JX8Y…Q","title":"팀 회의","start":"2026-12-03T15:00:00+09:00","end":"2026-12-03T16:00:00+09:00","tz":"Asia/Seoul","all_day":false,"cal":{"id":"cal-01jx8y2k","name":"업무"},"tint":"ocean","links":[]},
 {"kind":"event","id":"01JX9…@2026-12-24","title":"휴가","start":"2026-12-24","end":"2026-12-27","tz":null,"all_day":true,"tint":"azalea"},
 {"kind":"todo","id":"01JX7…","title":"보고서","due":"2026-12-03T18:00:00+09:00","tz":null,"done":false,"list":{"id":"…","name":"업무"},"tint":"forest","star":false,"recurring":false},
 {"kind":"holiday","date":"2026-12-25","title":"성탄절"}]}
```
- `kind:"todo"` 줄은 `DueItem` 필드 그대로 + `kind`, `holiday`는 `--holidays`일 때만. 종일 `end`는 배타.
- 모호(`--strict`): `{"v":1,"error":"ambiguous","candidates":["2026-12-03T03:00:00+09:00","2026-12-03T15:00:00+09:00"]}`.

## 21. crate·의존성·크기
- `glasslet-day-core`(UI 없음): ics 읽기·쓰기(작은 자체 파서, 모르는 줄 보존), vdir 스캔·색인, 모델, 반복 펼치기·예외·범위 고치기, `quick::parse`, 가져오기·내보내기, 휴지통, 충돌 감지, `reminders::sync`, `links_to`·`relink`, `paths::day_dir`. 지금 시각은 trait로 주입.
- `glasslet-day`: Slint UI, 수신함, 1초 감시. 앱 crate만 todo-core를 같이 쓴다.
- **공용 0차**(계약 10.8, 먼저 착수하는 앱의 첫 단계): cal-core `parse_when`·`parse_span`·`phrase::relative`, shell `id`(ULID)·`search`(Memo에서 옮김)·잠금 위치 `<state>`, ui `DatePicker`·반복 시트·md 렌더 부품, Clock의 두 core 링크·sync 호출·`done(id, expect_due)`.
- 의존성: `jiff`, `serde_json`과 shell `id` 외에 새 crate 없음. `icalendar`·`ical` crate는 쓰지 않는다(크기, 모르는 줄 보존).
- 크기 목표: `glasslet-day` 릴리스는 지금 앱들(약 16 MB)에 +0.5 MB 안, `glasslet-cli`(약 1.9 MB)는 day-core + todo-core로 +0.4 MB 안, Clock은 두 core 링크 증가를 재서 기록.

## 22. 성능
- 목표: 일정 파일 5,000개 + 반복 500개에서 시작 < 300 ms(색인 있으면 < 100 ms), 기간 넘기기 < 5 ms, 메모리 < 80 MB(실측 후 조정).
- **색인 `<state>/day/index.json`**: 경로·mtime·크기·해시·요약(UID, 시작·끝, 반복 여부, 캘린더, `links`)과 데이터 폴더 경로(다르면 다시 만듦). Day·CLI·Clock이 같이 쓰므로 day 잠금 안에서 `write_atomic`(파생 값이라 데이터 쓰기가 아님, 지우면 전체 훑기). Clock이 이것을 읽는 비용(RSS, 하루 한 번 sync 시간)을 재서 CLOCK 문서에 기록.
- 단일 일정은 시작 순 + 끝 최대값으로 기간 찾기. 반복은 **보이는 기간 ± 한 달만** 펼치고 기간 키로 캐시, 바뀐 시리즈만 버림.
- 그리기: 월 칸 칩은 보이는 수만, 목록은 보이는 줄만(가상화, 23절 시험), 격자 선은 한 장.

## 23. 구현 전 작은 시험(Slint, 안 되면 대체)
| 시험 | 대체 |
|---|---|
| 목록 가상화(저장소에 `ListView` 쓴 곳 없음): 수천 줄 스크롤 | 보이는 기간만 만드는 자체 창 Repeater |
| 목록 위로 펼치기 + 스크롤 자리 고정 | "지난 일정 보기" 줄을 누르면 그 달로 뛰기(자리 고정 없음) |
| 한 줄 입력 안 해석 범위 밑줄 | 밑줄 없이 칩만 |
| 파일 끌어놓기(winit 훅) | ≡ 메뉴 "가져오기"만 |
| 월 6×7 칸 + 칩 수백 개 FemtoVG 그리기 | 칸당 칩 수 줄이기, "+n" |
| 시트 안 DatePicker·TimeKeypad 겹침(팝업 층) | 시트 안에 펼치는 꼴 |
| 옮기기 모드 중 키 포커스 유지 | `E` 시트로만 |

## 24. 접근성·언어
- 고정 키는 `OsModifiers`로 뿌리에서. 모든 동작이 한 키와 마우스 둘 다로, 메뉴에만 있는 동작이 없다(`O`). 끌기는 `V`·`E`·`[` `]`로 대신한다. 누를 것은 28 px 이상.
- Tab은 모든 버튼, 포커스 링. 낮은 불투명도 판, 대비 4.5 이상(목표 4.8). 고대비·확대는 데스크톱 것.
- 공휴일·주말은 색만으로 뜻을 전하지 않는다(이름 줄).
- 한국어·영어(`@tr`, `strings.tsv`). 날짜 꼴은 `date_style`과 언어. 빠른 추가는 두 언어 말을 받는다.
- 한글 조합은 입력칸 안에서(XIM on-the-spot). 조합 중 Enter는 음절 확정만(UX 3절, 같은 미확인 항목).

## 25. 시험
- day-core 단위: ics 왕복(접힌 줄, 이스케이프, CRLF, 모르는 줄·비DISPLAY VALARM 바이트 보존, 안 고친 파일은 안 씀), 버전 고정, RRULE 펼치기(격주, 말일, N번째 요일, UNTIL/COUNT, EXDATE), 덮어쓰기 짝, 이번만·모두(시작 옮김, **BYDAY 옮김**, **종일↔시각 RECURRENCE-ID 꼴**, **UNTIL UTC**), 이후 모두(COUNT 나눔), **SEQUENCE·LAST-MODIFIED 올림**, 읽기 전용 규칙, 음력(RRULE 없음, 윤달, 2050 경계), 서머타임 두 경우, floating·UTC, 종일 포함 입력 ↔ 배타 저장, `id::split`(`x@google.com`, `x@2026-12-24`).
- 쓰기 충돌: 잠금 안 다시 읽기, 해시가 다를 때 속성 합치기와 시트 표시, 500 ms 저장과 밖의 쓰기 겹침, 밖에서 바뀐 뒤 되돌리기 거부, 잠금 실패 재시도, 읽기가 아무것도 쓰지 않음.
- 충돌 사본·같은 UID 감지, 휴지통 `X-GLASSLET-DELETED`와 30일 비움, 캘린더 이름 바꾸기가 폴더를 안 바꿈, khal `color` → 틴트.
- 가져오기: 구글·Thunderbird·Apple 표본(UID `@`, VTIMEZONE, VALARM), SEQUENCE로 새 것만, 나쁜 UID 교체·되돌림, 왕복.
- 빠른 추가: 한·영 문장 표, `@`·`#`·따옴표, 1~6시 규칙, 칩 ×.
- 알림: 항목 id `#-10m`, 지난 미완 항목 유지, 내용 같으면 안 씀, 충돌 사본 지움, 항목에 rrule 없음, 지난 항목 두 조건(옮긴·지운 회차, 바뀐 알림 값 제외), 닫은 알림 뒤 다른 쓰기가 와도 되살아나지 않음, Clock 최종 ack 뒤 sync로 예외 시리즈 다음 회차, 휴지통·되돌리기.
- 성능: 22절 목표(릴리스), 색인 공유.
- CLI: 모든 명령 `--json` 스냅샷, 종료 0/1/2, `--strict`, `agenda` 순서와 `--holidays`.
- UI(헤드리스 sway, CLAUDE.md 방법, `GLASSLET_CONFIG_DIR`·`GLASSLET_DAY_DIR`·`GLASSLET_TODO_DIR`·`GLASSLET_STATE_DIR`은 임시): 월·목록·오늘판(1.5차 주·일) × 라이트·다크 × 한·영, 그날 목록 팝업, 시트·범위 줄·공용 시트, 처음 켤 때·빈 달, 키 전부 한 번의 `wtype`, `wtype -M ctrl|shift|alt`, `tools/vp/vp`로 칸 클릭·끌기, 28 px 측정, 자정 넘김(시계 주입), `grim` 중간 프레임, `GLASSLET_SYSTEM_MOTION=reduce`. 실제 GNOME·고정 키·Windows는 "미확인".
- UI-CHECKLIST 0절 표를 모든 화면·팝업마다.

## 26. 단계
- **0차(공용, 계약 10.8)**: 21절 목록. todo-core가 늦으면 Day는 `due_between` 빈 결과 플래그로 먼저.
- **1차 (day-v0.1)**: vdir 저장·색인·휴지통·충돌 사본 알림, 월·목록·오늘판(그날 목록 팝업), 빠른 추가, 일정 시트(반복·음력·알림·링크), 이번만·모두, 캘린더 패널, 공휴일·음력, 할일 마감 표시·체크·할일로, 알림 sync, 수신함·열기, CLI core(`ls show add quick edit mv rm restore skip next todo open cal doctor import`, `agenda`), `Ctrl+C/V`, 23절 시험, 헤드리스 시험.
- **1.5차**: 주·일 격자 + 끌기·`Z`, 이후 모두, 충돌 정리 페이지와 `day conflicts`, 휴지통 `trash ls`, 여러 개 고르기·`Ctrl+A`·일괄 동작, .ics 가져오기·내보내기(GUI·CLI)와 외부 VTIMEZONE 맞추기.
- **2차**: 연 보기, 엄격한 VTIMEZONE 내보내기, VTODO → Todo, 검색 필터 문법(`@캘린더`, 기간), 인쇄용 md 표.
- **3차**: 동기화(CalDAV·구글, 계약 9절 따로 결정), 정말 필요하면 위젯 창.

## 27. 위험
- **ics의 끝없는 변종.** 읽기 실패 파일은 건드리지 않고 보존, 표본을 늘린다.
- **파일 수천 개.** Windows·OneDrive 훑기 → 색인, 실측.
- **Slint 가능성 미확인.** 가상화·스크롤 고정·입력 밑줄·끌어놓기 → 23절을 1차 첫 주에, 대체가 있다.
- **선행 부품.** 0차가 늦으면 1차가 밀린다 → 0차를 따로 낸다.
- **기기 사이 동시 편집.** 잠금은 한 PC 안만 → 충돌 사본 감지·알림이 유일한 방어, 시험으로 고정.
- **음력 2050 한계**, 시트·doctor에 표시.
- **큰 누를 곳과 끌기.** 작은 칩·손잡이 → 그날 목록 팝업, 28 px, `V`·`E` 키 길.
- **Memo 링크 끊김.** Day의 메모 링크 칩은 1차지만 Memo의 `relink` 호출은 Memo 다음 판에 들어온다. 그때까지 메모 이름을 바꾸거나 옮기면 Day 쪽 링크는 "찾을 수 없음"으로 보인다(지우지 않음, relink가 오면 다시 맞춤).
- **Clock 크기·메모리.** day-core·색인 읽기가 상주 메모리를 늘림 → 재서 기록, 넘으면 sync만 떼어 낸 작은 함수로.

## 28. 열린 결정 → 확정 (기현님 2026-12-03: "추천대로", 아래 굵은 제안이 결정)
1. 저장 형식: **vdir, 일정당 .ics**(제안) / 캘린더당 .ics 하나 / JSON + 가져오기·내보내기.
2. 첫 화면: **월**(제안) / 목록 / 마지막 본 보기.
3. 위젯: **좁힌 창 = 오늘판**(제안, Clock과 같음) / 따로 위젯 창.
4. 반복 고치기 범위: **매번 묻고 기본 "이번만"**(제안) / 기본 "모두".
5. 옮기기 모드 키: **`V`**(제안) / 다른 글자 / 두지 않음(`E`만).
6. 음력 표시 기본: **1일·15일**(제안) / 매일 / 끔.
7. 토요일 파랑: **켬, `Look`에 새 토큰 하나**(제안, 한국 달력 관습) / 일요일·공휴일만 빨강.
8. 기본 알림: **없음**(제안) / 10분 전.
9. 첫 캘린더: **"내 일정" azalea 하나**(제안) / "개인"·"업무" 둘.
10. 데이터 폴더를 아무 폴더(khal 폴더 등)로: **예**(제안, Memo와 같음) / 고정.
11. 자동 시작: **기본 끔**(제안) / 켬.
12. 단축키 글자 `A`·`D`·`K`·`L`·`H`·`Z`·`G`: 이대로(제안) / 다른 글자.

## 29. 바뀐 점
- 초안 3(2026-12-02, Fable 2회차·계약 갱신): 알림 항목 `rrule` 없앰, sync는 모든 기기 acks를 읽고 지난 항목 세 조건, `open.id` = 회차, 창 상태는 `<state>/day/window.json`, `<state>` 파일에 데이터 폴더 경로, 링크는 한쪽(만든 항목 또는 붙인 항목), 색인 요약에 `links`, 칸 더블클릭 뜻 없앰·같은 칸 다시 = 닫기, Esc는 옮기기 모드 먼저·옮길 때 팝업 닫고 칩 이동, 범위 줄 첫 Esc는 시트로, 월 팝업 끌기 없앰, `day import` 1차·`trash ls`·`conflicts`·`Ctrl+A`는 1.5차, Memo relink 전 링크 끊김 위험.
- 초안 4(2026-12-02, Fable 3회차): sync는 acks를 읽지 않고 지난 항목은 두 조건(회차 열림·알림 값 그대로, at+24시간)으로 ack와 상관없이 남김. Fable 4회차 통과.
- 초안 2(2026-12-02): 계약 v2·v3 반영(데이터 변경은 주인 core 직접, 수신함은 화면 일, 잠금 `<state>`·잠금 안 다시 읽기, 읽기는 안 씀, 충돌 사본 1차 알림, 휴지통 색인 없음, sync = 지난 미완 + 다음·최종 ack 뒤 Clock 호출·rrule은 COUNT 없이, 항목 id `#-10m`, 링크는 만든 쪽만 + `links_to`, `relink`, 포함 입력·배타 저장, 모호 규칙·`--strict`, CLI 표, 공통 키 `U`·`Alt+화살표`·`[` `]`·`O`, 공용 시트 바로 반영, 28 px, 공용 0차). Fable 감수 반영: 캘린더 폴더 = 바뀌지 않는 id + `cal:{id,name}`, 색인 잠금·Clock 비용 측정, 음력은 RRULE 없이, "모두" 고치기 세부(BYDAY·VALUE=DATE·UNTIL UTC·SEQUENCE)·비DISPLAY VALARM 보존, 월 칸 = 그날 목록 팝업·격자 최소 크기, `V` 옮기기 모드·키 길, 1차 축소와 1.5차, 23절 Slint 시험, 빈 화면·khal 색·자정·지난 할일·Clock 꺼짐 표시·바깥 변경 뒤 되돌리기·데이터 폴더 찾기, `valid_open` 조건과 날짜 꼴 UID, 공휴일 `Look.danger-ink`, 공통 설정 줄, 범위 고르기 전 시트 유지.
- 초안 1(2026-12-02): 처음 씀. 계약 변경 제안 다섯은 계약 v2가 받아들임.

## 30. 1차 구현 메모 (2026-12-03)
구현: `glasslet-day-core`, `glasslet-cli day|agenda`, `glasslet-day`, 공용 0차 일부. 설계와 다르게 한 것과 남은 것:
- **공용 0차 범위**: Day가 먼저라 Day에 필요한 것만 했다(cal-core `when`·`month_grid`, shell `id`·`shared`, ui `DatePicker`·`Look.sat-ink`). Memo 검색 옮기기·md 렌더 부품은 Todo 때. 초성 찾기는 Clock처럼 memo-core를 쓴다.
- **반복 시트**: Clock 알람 시트의 반복 "더보기"를 꺼내지 않았다. Day는 메뉴(반복 안 함·매일·평일·매주·매월·매년·음력 매년)로 고르고, 복잡한 규칙은 CLI `--rrule`. 공용 반복 시트는 Todo 때 Clock과 같이 꺼낸다.
- **색인 파일**(`<state>/day/index.json`) 없음: 매번 폴더 전체를 읽는다. `links_to`도 전체에서 찾는다. 일정 수천 개에서 느리면(22절) 그때 만든다.
- **속성 단위 합치기**(14.5) 없음: 바깥에서 바뀌면 쓰지 않고 시트에 "바깥에서 바뀜 · 바깥 것 보기 / 내 것으로 덮기".
- **빠른 추가 밑줄**(23절 시험): 칩만(대안). 목록은 Flickable(일정 두 달치씩). 파일 끌어놓기 없음(가져오기는 CLI).
- **할일**: Todo가 아직 없어 `NoTodo`(빈 결과, "할일로"는 "Todo가 설치되지 않았어요"). 마감 표시·체크·할일로는 todo-core가 생기면 `TodoSource`로 붙는다.
- **Clock**: 최종 ack(`done|dismissed|missed`)를 쓴 뒤와 날이 바뀔 때 `day_core::reminders::sync()`를 부른다. 헤드리스에서 확인: 울림 → 끄기 → 다음 날 알림이 써짐 → 다른 수정 뒤에도 끈 알림이 다시 울리지 않음.
- **sync 보충(계약 10.2)**: 지난 항목은 이미 `day.json`에 있던 것만 남긴다. 알림 시각이 지난 뒤에 만든 일정의 알림은 쓰지 않는다(Clock이 "놓친 알림"으로 띄우지 않게).
- **모두 고치기**: 제목·장소·메모를 바꿀 때, 같은 값을 갖고 있던 바뀐 회차(RECURRENCE-ID)도 따라 바뀐다.
- 창 가져오기(≡ ".ics 가져오기")는 CLI 안내만(1.5차).
- **성능**(릴리스 CLI, 일정 파일 5,000개 + 반복 500개 + 알림 1,000개, 이 PC): 전체 읽기 0.08초·11 MB, `day ls --month` 0.12초, 쓰기 한 번(잠금·다시 읽기·쓰기·알림 sync) 0.15초. 22절 목표(시작 < 300 ms) 안이라 색인은 아직 두지 않는다. Clock의 sync도 같은 쓰기 비용이고, 최종 ack 뒤와 하루 한 번만 돈다.
- **agy 교차 검증(2026-12-03)**: 치명 5·중요 약 25를 고침(2f52c54 외). 남긴 사소한 것: `--strict --json`의 후보 목록 객체, 서머타임을 넘는 `V` 옮기기의 미리보기 시각, 시간 키패드 포커스를 한 박자 늦추기.
- **1차에서 아직 없는 것**: 시트의 링크 고르기(지금은 보기만), 시간대 줄(다른 시간대 일정은 시스템 시각으로 보임), 자동 시작 설정, 저장 실패의 자동 재시도(지금은 "다시 시도" 버튼), 월 보기 `Shift+화살표` 여러 날 고르기. 실제 GNOME·KDE·Windows, 다시 알림이 sync를 넘어 살아남는지의 실측, 고친 뒤 Clock 연동 재실측, `Alt` 조합·움직임 줄이기 확인은 미확인.
- 패키지(deb·rpm·MSI·Flatpak·Snap)에 아직 `glasslet-day`를 넣지 않았다.

## 31. 클라우드 동기화 (기현님 2026-12-03: "각종 클라우드 캘린더 서비스와 공식 API로 동기화", "추천대로")
결정: ① 구글 캘린더(Google Calendar API v3) ② CalDAV(RFC 4791, 6578: iCloud·네이버·Nextcloud·Fastmail…) ③ Microsoft 365(Graph)는 그다음. 구글 OAuth 클라이언트는 기현님 계정으로 등록(안내는 §31.6). 비밀(토큰·앱 비밀번호)은 OS 키체인. 스위트 원칙 "네트워크는 계산기 환율만"은 Day에서 바뀐다: 사용자가 더한 서비스와만 통신한다.

### 31.1 구조
- 새 crate `glasslet-day-sync`(UI 없음): HTTP(`ureq`, 이미 트리에 있음), XML(`roxmltree`, 트리에 있음), 계정·상태 저장, CalDAV, 구글, 동기화 엔진. day-core는 네트워크를 모른다(Clock은 계속 day-core만 링크).
- **비밀은 `glasslet-shell::secrets`**: 리눅스 Secret Service(D-Bus, zbus는 이미 트리에), Windows 자격 증명 관리자, macOS `security`. 열쇠 이름 `glasslet-day:<계정 id>`. 데이터 폴더·설정 파일·로그에 비밀을 쓰지 않는다.
- 계정: `<config>/day/accounts.json` `{v, accounts:[{id, kind:"google"|"caldav", name, url, user, calendars:[{remote, local, name}]}]}`.
- 원격 캘린더 하나 = 로컬 캘린더 폴더 하나(새 id, `calendar.json`에 `"remote":{"account","id"}`). 그래서 기존 화면·CLI·알림이 그대로 동작한다.
- 동기화 상태(기기마다): `<state>/day/sync/<계정 id>.json` = 캘린더마다 동기화 토큰(구글 `syncToken`, CalDAV `sync-token` 또는 ctag)과 일정마다 `{href·원격 id, etag, 마지막으로 맞춘 내용 해시}`.

### 31.2 한 번의 동기화(캘린더마다, Day 잠금 안에서 쓰기)
1. **받기**: 토큰 이후 바뀐 것(없으면 전체). 원격만 바뀜 → 로컬 파일을 원격 내용으로. 원격에서 지워짐 → 로컬을 휴지통으로.
2. **올리기**: 로컬 해시가 기록과 다름 → PUT(CalDAV, `If-Match: etag`)/PATCH(구글). 새 로컬 파일 → 만들기. 기록에 있는데 로컬에 없음(휴지통) → 원격 지우기.
3. **둘 다 바뀜**: 원격을 제자리에, 로컬 것은 충돌 사본으로 남긴다(§14.6 "이쪽 남기기"로 고름). 조용히 버리지 않는다.
4. 412(etag 어긋남)·410(토큰 만료) → 그 캘린더를 전체 다시 받기로.
- 모르는 iCalendar 줄은 CalDAV에서 그대로 오간다(파일 = 원격 .ics). 구글은 JSON이라 아는 필드만 바꾸고(PATCH) 나머지는 건드리지 않는다.

### 31.3 언제
Day가 켜질 때, 로컬 쓰기 3초 뒤(모아서), 5분마다(설정), ≡ "지금 동기화", CLI `day sync`. 실패하면 머리 줄에 작은 표시와 다음 시도(1·2·4…최대 30분). 오프라인이면 조용히 기다린다.

### 31.4 구글
- OAuth 2.0 설치형 앱: PKCE + 루프백(`http://127.0.0.1:<임의 포트>`)으로 시스템 브라우저에서 로그인. 범위는 `calendar.events`와 `calendar.calendarlist.readonly`(최소).
- 클라이언트 정보는 내장(§31.6). 파일이 있으면 그것이 먼저: Suite 공용 `<config>/google-client.json`(Cloud 콘솔에서 내려받은 JSON, Memo 드라이브 동기화와 같이 씀; 옛 자리 `<config>/day/google-client.json`도 읽음). 갱신 토큰은 키체인(앱마다 따로).
- 변환: `start.date|dateTime+timeZone`, `recurrence[]`(RRULE·EXDATE·RDATE 문자열), 바뀐 회차는 `recurringEventId`+`originalStartTime`, 알림은 `reminders.overrides`(popup), 색은 캘린더 색 → 가장 가까운 틴트.

### 31.5 CalDAV
- 발견: `/.well-known/caldav` → `current-user-principal` → `calendar-home-set` → `PROPFIND Depth:1`(VEVENT를 담는 캘린더만).
- 바뀐 것: `sync-collection`(RFC 6578), 없으면 `getctag`/`getetag` 비교. 일정 = .ics 하나(`GET`/`PUT`/`DELETE`, `If-Match`·`If-None-Match: *`).
- 로그인: 사용자 이름 + 앱 비밀번호(iCloud·네이버는 앱 전용 비밀번호). HTTPS만 받는다(로컬 주소 제외).

### 31.6 구글 OAuth 클라이언트(내장, 2026-12-06 3b1a24c)
스위트에 내장 클라이언트가 있어 사용자는 설정 › Google을 누르고 브라우저에서 로그인만 한다. 내려받을 파일 없음. 내 클라이언트를 쓰고 싶으면 스위트 클라이언트 파일 또는 `glasslet-cli day account add google --client FILE`(옛 방법, 아직 동작). 도움말과 안내 토스트는 이 방법만 말한다(GCAL-PARITY D.1 S2).

### 31.7 CLI
`day account ls | add caldav URL --user U [--password -] | add google [--client FILE] | rm ID`, `day sync [--account ID] [--dry-run]`. 비밀번호는 표준입력이나 키체인으로만 받는다(명령줄 인자 금지).
