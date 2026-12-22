# 코드 현대화 계획

UNIM 현대화(from104/unim PR 60 이후)와 같은 항목을 Glasslet에 적용하는 계획과 결과. 2026-12-22 시작.

## UNIM 항목과 대응

| UNIM 항목 | Glasslet |
| --- | --- |
| 공통 의존성을 `[workspace.dependencies]`로 | 적용(1단계) |
| CI clippy 게이트 | 이미 있음(세 OS). `--workspace` 명시 |
| `cargo deny` 게이트 | 적용(1단계). Android 앱의 잠금 파일도 검사 |
| 의존성 올림, 안 쓰는 의존성 제거 | 적용(1단계) |
| 설정 YAML → JSON | 해당 없음. 처음부터 JSON |
| `once_cell` → `std` | 해당 없음. 쓰지 않음 |
| chrono·daemonize 교체 | 해당 없음. jiff를 쓰고 데몬이 없음 |
| edition 2024 | 이미 적용됨 |
| zbus 5 | 이미 적용됨 |
| clippy `pedantic` | 적용(2단계) |
| 큰 파일 분할 | 적용(3단계) |

## 단계

1. **의존성과 게이트.** 공통 의존성 모음, 의존성 올림, 안 쓰는 의존성 제거, `deny.toml`·`tools/deny.sh`·CI `supply-chain` 작업. 동작 변경 없음.
2. **clippy `pedantic`.** 모든 크레이트와 Android 작업 공간에서 켜고 경고 0. `#[allow]`와 항목별 끄기를 쓰지 않는다.
3. **큰 파일 분할.** 앱의 `main.rs`(Memo 8,600줄, Todo·Calc·Day 4,000줄대)를 기능별 모듈로 옮긴다. 옮기기만 하고 동작은 바꾸지 않는다.

단계마다 커밋을 나눈다.

## 올리지 않은 것

- `x11rb` 0.14, `zbus` 6: winit·arboard와 accesskit이 0.13과 5를 쓴다. 올리면 두 판이 함께 들어가 바이너리가 커진다. 상류가 올린 뒤 따라간다.
- `jni` 0.22(Android): Android 앱에 0.21과 0.22가 이미 함께 들어 있다. 직접 쓰는 쪽을 올리는 일은 JNI 코드 28곳을 고쳐야 하고 기기 시험이 필요해 따로 다룬다.

## 검증

- 의존성 모음: `cargo metadata` 해석 결과(기능·의존)를 Linux와 Windows 대상에서 전후 비교해 같음을 확인한다.
- `cargo test --workspace`, `tools/warnings.sh`(Linux·Windows check·Android), `tools/deny.sh`.
- 격리 세션(`tools/iso/iso.sh`)에서 다섯 앱을 띄워 화면을 확인한다.
- agy 교차 검증 뒤 devel에 병합한다.

## 결과 (2026-12-22)

- `main.rs` 줄 수: Memo 8,621 → 758, Todo 4,607 → 435, Calc 4,202 → 179, Day 4,111 → 444. 코어 크레이트의 큰 파일(`gtasks/mirror.rs`, 각 `store.rs` 등 2,000줄대)은 나누지 않았다.
- `tools/warnings.sh`: Linux, Windows(`x86_64-pc-windows-gnu`), Android 여섯 작업 공간에서 0. `tools/deny.sh` 통과.
- `cargo test --workspace` 729건 통과.
- 0.4.5와 새 판의 `glasslet-cli`에 같은 명령 묶음을 같은 데이터로 실행: 출력·종료 코드·저장 파일 225건 비교, 내장 Google 클라이언트 유무(로컬 빌드에는 없음)로 달라지는 6건 말고는 같다.
- agy 교차 검증: 본문이 바뀐 함수를 20묶음으로 나누어 검토. 고친 것은 RRULE 오류 문구 하나와 Calc 창 복원의 `RefCell` 빌림 하나.
- 확인하지 않은 것: Windows와 Android 실기기에서의 실행, 실제 Google 계정 동기화.
