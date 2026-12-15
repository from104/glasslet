# glasslet-cli

[English](README-en.md)

[Glasslet Suite](../../README.md)의 명령줄 도구. 하나의 실행 파일에 앱마다 하위 명령이 있다. UI 의존성 없음. 앱과 같은 core crate와 파일을 쓰므로 스크립트와 창이 같은 기록과 설정을 본다.

| 하위 명령 | 상태 |
|---|---|
| `calc` | 동작: 수식, 단위, 환율, 진법과 비트 연산, 기록, 메모리 |
| `clock` | 동작: 현재 시각, 음력과 공휴일, 알람, 타이머, 스톱워치, 알림 |
| `day` | 동작: 일정 보기·추가(문장 입력도 가능: `day quick`)·수정·이동·삭제, 달력, 가져오기, 구글 캘린더·CalDAV 동기화 |
| `todo` | 동작: 할 일 추가(`--parse`면 문장 입력도 가능)·보기별 목록·수정·완료·하위 할 일·별표·휴지통, 구글 태스크 동기화 |
| `memo` | 동작: 메모 새로 만들기·가져오기·목록·검색·보기·수정·이동·색·삭제·복원, 보드, 잠금, 휴지통, Drive 동기화 |

## calc

```sh
glasslet-cli calc "2^64+1"              # 64자리 수식
glasslet-cli calc unit 10 km mi         # 단위 변환 (`unit ls`로 목록)
glasslet-cli calc cur 100 USD KRW       # 환율 (`cur update`로 갱신)
glasslet-cli calc radix ff --to 2       # 진법. 비트 연산은 `radix bit and 12 10`
glasslet-cli calc history ls            # 기록·휴지통·복원 (영구 삭제는 `--purge`)
glasslet-cli calc memory set 42         # Calc의 MS/MR이 쓰는 메모리
echo "sin(30)+cos(60)" | glasslet-cli calc --json
```

`-s`는 계산을 기록에 저장, `-m <글>`은 메모 첨부, `--lines`는 표준입력의 줄마다 계산. 전체 옵션은 `glasslet-cli calc --help`.

## clock

```sh
glasslet-cli clock now --tz Europe/Paris --lunar   # 여기와 다른 곳의 시각, 음력 날짜와 함께
glasslet-cli clock lunar --to-solar 10.12          # 음력을 양력으로(1900~2050)
glasslet-cli clock alarm add 07:30 --days mon-fri --skip-holidays
glasslet-cli clock alarm add 08:00 --lunar 03-15   # 매년 음력 날짜에
glasslet-cli clock alarm next --count 5            # 다음에 울릴 시각들
glasslet-cli clock timer start 25m --label 차      # 실행 중인 Clock 필요(없으면 종료 코드 3)
glasslet-cli clock timer stop 3f                   # 원래 길이로 멈춤. 지우기는 `timer rm`
glasslet-cli clock remind "약 먹기" --in 30m
glasslet-cli clock face flip                       # 시계판: analog, digital, flip, next(바꿔 가며). 인자 없으면 현재 값
glasslet-cli clock doctor                          # Clock 실행 여부, 폴더, 트레이, 소리 점검
```

시각 형식: `07:30`, `7:30pm`, `0730`, `오후 7시 30분`. 길이 형식: `25m`, `1h30m`, `90s`, `1:30:00`. id는 앞부분만 써도 된다. 전체 목록은 `glasslet-cli clock --help`.

## day

```sh
glasslet-cli day ls --week                          # 이번 주 일정
glasslet-cli day quick "내일 3시 회의 1시간 @업무"      # 앱의 빠른 추가처럼 한 줄로
glasslet-cli day add "치과" --at "2026-12-10 15:00" --for 1h --remind -30m
glasslet-cli day sync                               # 구글 캘린더나 CalDAV와 지금 동기화
glasslet-cli day maximize                           # Day 창을 작업 영역에 최대화(꺼져 있으면 띄움). on|off, 없으면 전환. 전체 화면은 `fullscreen`
```

나머지(달력, 반복, 음력, 휴지통)는 `glasslet-cli day --help` 참고.

## todo

```sh
glasslet-cli todo add "보고서 내일 3시 @업무 #보고 !" --parse   # 제목에서 마감, 목록, 태그, 별표 추출
glasslet-cli todo ls --view today
glasslet-cli todo done <ID>
glasslet-cli todo sync                              # 구글 태스크와 지금 동기화
glasslet-cli todo maximize                          # Todo 창을 작업 영역에 최대화(꺼져 있으면 띄움). on|off, 없으면 전환. 전체 화면은 `fullscreen`
```

나머지(하위 할 일, 순서, 반복, 휴지통)는 `glasslet-cli todo --help` 참고.

## memo

```sh
echo "회의록" | glasslet-cli memo new - --title 회의 --board 업무 --tint forest
glasslet-cli memo ls --board 업무 --search 회의      # 최신순. --search는 앱과 같은 순위(초성 포함)
glasslet-cli memo show 회의 --raw                   # 본문만
glasslet-cli memo edit 회의 "추가 내용" --append
glasslet-cli memo rm 회의                           # 휴지통으로. --purge는 영구 삭제
```

| 명령 | 동작 |
|---|---|
| `new TEXT\|-` | 새 메모. `--title`, `--board`, `--tint`, `--created WHEN`, `--open`. `-`는 표준입력 |
| `import FILE...` | 파일마다 메모 하나(`.md`, `.markdown`, `.txt`). `--board`, `--tint`, `--created WHEN\|file\|now`(기본 `file`: 파일 시각) |
| `import --jsonl` | 표준입력 한 줄마다 메모 하나: `{"text","title","board","tint","created"}`. 쓰기 전에 모든 줄을 검사하고, 잘못된 줄이 있으면 아무것도 만들지 않는다(종료 코드 2) |
| `ls`, `search Q` | 목록과 검색. `--board`, `--limit`, `--conflicts`, `ls`만 `--search` |
| `show ID`, `edit ID [TEXT\|-]` | 보기(`--raw`)와 수정(`--append`). 본문 인자가 없으면 `$EDITOR` |
| `mv ID... BOARD`, `tint ID... T` | 보드 이동(`""` 또는 `/`는 바탕화면), 색(autumn, forest, azalea, amethyst, ocean, grey) |
| `open [ID]` | Memo 창에서 열기. ID가 없으면 목록 |
| `rm ID... [--purge]`, `restore ID...` | 휴지통으로, 휴지통에서 복원 |
| `trash ls`, `trash empty [--yes]` | 휴지통 목록과 비우기 |
| `board list\|new NAME [--in B]\|rename B NAME\|delete B [--yes]` | 보드. 메모가 든 보드의 삭제는 `--yes`가 있어야 하며 없으면 내용을 알리고 종료 코드 3 |
| `lock ID... [--set]`, `unlock ID...` | 잠금(암호화)과 영구 해제. `--set`은 첫 암호를 만들고 복구 키를 한 번 출력 |
| `lock ID... --new-key [--name N]`, `lock ID... --key PREFIX` | 새 열쇠(그 메모만의 암호)나 `key ls`의 열쇠로 잠금 |
| `lock --board B [--new-key\|--key PREFIX]`, `unlock --board B` | 보드 잠금. 보드의 메모와 새 메모가 잠긴다. 열쇠를 주면 보드 암호 |
| `lock --change-password` | 지금 암호로 열리는 모든 열쇠의 암호 변경. 표준입력의 첫 줄이 현재 암호, 다음 줄이 새 암호 |
| `key ls`, `key split ID... [--name N]`, `key merge PREFIX... --into PREFIX`, `key passwd PREFIX`, `key rename PREFIX NAME` | 열쇠 목록, 새 열쇠로 나누기, 한 열쇠로 합치기, 열쇠별 암호 변경, 이름 변경([MEMO-LOCK-KEYS.md](../../docs/MEMO-LOCK-KEYS.md)) |
| `hide` | 실행 중인 Memo가 열린 잠긴 메모를 모두 바로 가림 |
| `lock --new-recovery` | 새 복구 키를 만들어 한 번 출력하고 이 기기의 복구 키 고정(`memo/recovery-pin`)을 바꾼다 |
| `lock --titles hide\|show` | 잠긴 메모의 `# 제목` 줄을 빼거나 넣는다(설정 `hideLockedTitles`). 잠긴 메모를 모두 다시 쓰므로 암호가 필요하다 |
| `sync [now\|status\|google\|off\|folder PATH\|default]` | Drive 동기화, 상태, 로그인, 데이터 폴더 |
| `sync pause [--for 1h]`, `sync resume` | `glasslet-cli sync pause`와 같다(아래 sync) |

- ID는 메모 id(`.md` 뺀 파일명)의 앞부분, 경로(`업무/20261213-0130.md`), 제목 중 하나. 여러 개와 맞으면 종료 코드 2와 후보 목록. 보드는 경로(`업무/회의`) 또는 앱 표기(`업무 › 회의`).
- 잠긴 메모: `show`, `edit`, `lock`, `unlock`은 `--password-stdin`으로 표준입력 첫 줄에서 암호를 읽는다(인자로는 받지 않음). 나머지 표준입력은 `edit ID -`의 본문. 잠긴 보드로 `new`, `import`, `mv`를 할 때도 `--password-stdin`이 필요하다(`import`는 파일·줄 전체에 암호 한 번). 잠긴 메모를 암호 보드로 `mv`하려면 `--reseal`. `--password-file F`는 열쇠마다 한 줄(`PREFIX<탭>암호` 또는 암호만, 열쇠마다 시도)로 여러 열쇠의 암호를 준다. 0.4.2에서 만든 열쇠로 잠근 메모(GLK2)는 0.4.1 이하에서 열리지 않는다.
- 잠긴 메모의 첫 줄(`# 제목`)은 `lock --titles hide` 전에는 디스크와 Google Drive에 평문으로 남는다. 제목을 평문으로 남기는 쓰기는 stderr와 JSON `warnings`로 경고한다. 보드 이름과 메모 id(날짜)는 암호화하지 않는다.
- `--created`: `2018-03-01`, `"2018-03-01 09:30"`, `2018-03-01T09:30:00+09:00`, Unix 밀리초. 시간대가 없으면 현지 시각. id와 파일 시각에 쓴다.
- `--data-dir DIR`(또는 `GLASSLET_MEMO_DIR`)로 다른 데이터 폴더. 종료 코드 `3`은 안전 확인에서 멈춤, `4`는 잠긴 메모에 암호가 없거나 틀림.

## 모든 하위 명령에 공통

- `--json`은 스크립트용 출력, `--config-dir <DIR>`은 다른 스위트 설정 루트. 목록은 모든 앱에서 `{"v": 1, "items": [...]}` 모양이다(0.4.2부터. 예전 키 `records`·`boards`·`entries`·`categories`·`currencies`와 clock의 맨 배열은 없어짐). 목록 밖의 값(`root`, `fetchedAt` 등)은 `items` 옆에 둔다.
- 입력은 표준입력(`-` 또는 파이프)으로도 받음.
- 종료 코드: `0` 성공, `1` 오류, `2` 잘못된 사용법, `3` 앱이 실행 중이어야 하거나 안전 확인에서 멈춤, `4` 잠김(암호 없음·틀림).
- `-h`·`--help`는 어디에 있어도 그 명령의 도움말만 출력하고 아무것도 실행하지 않는다(`glasslet-cli memo lock --help`). 본문이 `--help`라면 표준입력(`-`)으로 넘긴다.
- `ls`와 `list`, `rm`·`remove`·`delete`는 어느 명령에서나 같다. 예외: `todo list`는 목록 관리, `todo ls`는 할 일 목록.
- `glasslet-cli sync pause [--for 1h]`는 이 PC에서 모든 앱의 자동 동기화를 멈춘다(1분~24시간, 지나면 스스로 끝남). `sync resume`으로 바로 끝낸다. 손으로 하는 `sync now`는 그대로 돈다. 대량 작업 앞뒤에 쓴다.
- 삭제는 휴지통으로 이동하고 `restore`로 복원. `--purge`일 때만 영구 삭제.

## 빌드

```sh
cargo run --profile fast -p glasslet-cli -- calc "1/3"
cargo build --release -p glasslet-cli    # target/release/glasslet-cli
```
