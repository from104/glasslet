# glasslet-cli

[English](README.md)

[Glasslet Suite](../../README-ko.md)의 명령줄 도구 하나에 앱마다 하위 명령이 있어요. UI 의존성이 없고 앱과 같은 core crate와 파일을 써서, 스크립트와 창이 같은 기록과 설정을 봐요.

| 하위 명령 | 상태 |
|---|---|
| `calc` | 동작: 수식, 단위, 환율, 진법과 비트 연산, 기록, 메모리 |
| `clock` | 동작: 현재 시각, 음력과 공휴일, 알람, 타이머, 스톱워치, 알림 |
| `day` | 동작: 일정 보기·추가(문장으로도: `day quick`)·고치기·옮기기·지우기, 달력, 가져오기, 구글 캘린더·CalDAV 동기화 |
| `todo` | 동작: 할 일 추가(`--parse`면 문장으로도)·보기별 목록·고치기·완료·하위 할 일·별표·휴지통, 구글 태스크 동기화 |
| `memo` | 아직 `memo sync`만(Drive 동기화, 상태, 로그인, 데이터 폴더). 메모 목록과 쓰기는 나중에 |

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

`-s`는 계산을 기록에 저장하고, `-m <글>`은 메모를 붙이고, `--lines`는 표준입력의 줄마다 계산해요. `glasslet-cli calc --help`에 전부 있어요.

## clock

```sh
glasslet-cli clock now --tz Europe/Paris --lunar   # 여기와 다른 곳의 시각, 음력 날짜와 함께
glasslet-cli clock lunar --to-solar 10.12          # 음력을 양력으로(1900~2050)
glasslet-cli clock alarm add 07:30 --days mon-fri --skip-holidays
glasslet-cli clock alarm add 08:00 --lunar 03-15   # 매년 음력 날짜에
glasslet-cli clock alarm next --count 5            # 다음에 울릴 시각들
glasslet-cli clock timer start 25m --label 차      # 실행 중인 Clock이 필요해요(없으면 종료 코드 3)
glasslet-cli clock remind "약 먹기" --in 30m
glasslet-cli clock doctor                          # Clock 실행 여부, 폴더, 트레이, 소리 점검
```

시각은 `07:30`, `7:30pm`, `0730`, `오후 7시 30분` 모두 돼요. 길이는 `25m`, `1h30m`, `90s`, `1:30:00`. id는 앞부분만 써도 돼요. 전체 목록은 `glasslet-cli clock --help`.

## day

```sh
glasslet-cli day ls --week                          # 이번 주 일정
glasslet-cli day quick "내일 3시 회의 1시간 @업무"      # 앱의 빠른 추가처럼 한 줄로
glasslet-cli day add "치과" --at "2026-12-10 15:00" --for 1h --remind -30m
glasslet-cli day sync                               # 구글 캘린더나 CalDAV와 지금 동기화
```

나머지(달력, 반복, 음력, 휴지통)는 `glasslet-cli day --help`에 다 있어요.

## todo

```sh
glasslet-cli todo add "보고서 내일 3시 @업무 #보고 !" --parse   # 제목에서 마감, 목록, 태그, 별표를 읽어요
glasslet-cli todo ls --view today
glasslet-cli todo done <ID>
glasslet-cli todo sync                              # 구글 태스크와 지금 동기화
```

나머지(하위 할 일, 순서, 반복, 휴지통)는 `glasslet-cli todo --help`에 있어요.

## memo

`glasslet-cli memo sync [now|status|google|off|folder PATH]`로 Memo의 Drive 동기화를 스크립트에서 돌려요. `glasslet-cli memo board list`는 보드마다 메모가 몇 개인지 보여 주고 `glasslet-cli memo board delete 보드`는 보드를 휴지통으로 옮겨요. 메모가 든 보드는 `--yes`를 붙여야 하고 없으면 무엇이 들었는지 말하고 3으로 끝나요.

## 모든 하위 명령에 공통

- `--json`은 스크립트용 출력, `--config-dir <DIR>`은 다른 스위트 설정 루트.
- 입력은 표준입력(`-` 또는 파이프)으로도 받아요.
- 종료 코드: `0` 성공, `1` 오류, `2` 잘못된 사용법.
- 삭제는 휴지통으로 옮기고 `restore`로 되살려요. `--purge`일 때만 영구 삭제해요.

## 빌드

```sh
cargo run --profile fast -p glasslet-cli -- calc "1/3"
cargo build --release -p glasslet-cli    # target/release/glasslet-cli
```
