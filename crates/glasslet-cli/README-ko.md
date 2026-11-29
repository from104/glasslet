# glasslet-cli

[English](README.md)

[Glasslet Suite](../../README-ko.md)의 명령줄 도구 하나에 앱마다 하위 명령이 있어요. UI 의존성이 없고 앱과 같은 core crate와 파일을 써서, 스크립트와 창이 같은 기록과 설정을 봐요.

| 하위 명령 | 상태 |
|---|---|
| `calc` | 동작: 수식, 단위, 환율, 진법과 비트 연산, 기록, 메모리 |
| `memo`, `todo`, `day`, `clock` | 앱과 함께 나와요. 지금은 계획 중이라고 답해요 |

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
