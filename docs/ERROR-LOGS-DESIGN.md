# 오류 로그 저장 설계 (연구, 2026-12-08)

> 상태: **1차 구현됨 (2026-12-08, 기현님 요청).** `glasslet_shell::logfile`, 여섯 실행 파일과 Android 다섯 앱의 시작, 구글 로그인·계정·동기화 오류, 설정의 "로그 폴더 열기"와 "지난 실행: 비정상 종료됨". 아직 안 한 것: "최근 오류 복사"(함수 `recent_errors`만 있음), 오류 문장 옆 복사 버튼, `glasslet-cli logs`, 남은 `eprintln!`과 `GLASSLET_DEBUG_*`를 `log`로 옮기기, 환율·업데이트 확인 실패 기록.
> 계기: 0.4.0 시험판의 구글 로그인 실패. 화면에는 "network: native-tls: unable to find any user-specified roots in the f…"까지만 보였고, 남은 기록은 없었다. 원인은 찾았지만(DEVELOP-en.md "HTTPS roots") 다음 문제는 로그 파일 하나로 바로 잡혀야 한다.

## 1. 지금 상태 (코드에서 확인)

| 항목 | 현재 |
|---|---|
| 데스크톱 로그 | 없음. `eprintln!`이 앱마다 흩어져 있다(cli 18, day 9, todo 8, clock 8, memo 4, shell 2, calc 2 등). |
| Windows | Calc·Memo(릴리스)와 Day·Todo·Clock은 `windows_subsystem = "windows"`라 **stderr가 아무 데도 가지 않는다.** 사용자 PC의 오류는 지금 전부 사라진다. |
| Android | `log` + `android_logger`로 logcat에만 쓴다. 폰에서 사용자가 꺼내 볼 수 없다. Java 쪽은 `Log.w("glasslet", …)` 한 곳. |
| panic | 훅 없음. 릴리스는 `panic = "abort"`, `strip = true`라 창이 그냥 사라지고 흔적이 없다. |
| 동기화 오류 | Day·Todo·Memo 동기화는 `last_error` 한 줄을 상태 파일에 남긴다. 마지막 것만 남고, 언제·몇 번인지는 없다. |
| 진단 스위치 | `GLASSLET_DEBUG_KEYS`, `GLASSLET_DEBUG_FONTS`가 각자 `eprintln!`한다. |

## 2. 목표

1. 오류의 **전체 문장**이 사용자 PC에 남는다. UI가 줄여 보여도 파일에는 다 있다.
2. 모든 앱·모든 플랫폼이 같은 방식이다(Calc, Memo, Clock, Day, Todo, CLI, Android 다섯 앱).
3. 작다: 새 의존성 없이(또는 `log` 하나), 바이너리 증가는 수십 KB 이하.
4. 개인정보를 남기지 않는다: 토큰·인증 코드·메모/할 일/일정 내용·이메일 주소는 파일에 쓰지 않는다.
5. 로컬에만 저장한다. 어디로도 보내지 않는다. 꺼내는 건 사용자가 한다.
6. 디스크를 무한히 쓰지 않는다.

## 3. 저장 위치

`glasslet_shell::paths::state_root()` 아래 `logs/`. state는 "이 PC에만 있는 것"이라 동기화되지 않고, XDG 규격도 로그를 state에 두라고 한다.

| 플랫폼 | 경로 |
|---|---|
| Linux | `~/.local/state/glasslet/logs/` (`$XDG_STATE_HOME`) |
| Flatpak / Snap | 샌드박스의 `XDG_STATE_HOME` 아래로 자동으로 간다(`~/.var/app/<id>/.local/state/…`). 따로 할 일 없음. |
| Windows | `%LOCALAPPDATA%\glasslet\logs\` (로밍되지 않음) |
| macOS | 관례상 `~/Library/Logs/glasslet/`. `state_root()`가 Application Support를 돌려주므로 로그만 예외로 둔다(Console.app이 이 폴더를 보여 준다). |
| Android | `noBackupFilesDir/logs/` (백업·기기 이전에 끼지 않음) + 지금처럼 logcat에도 |
| 시험 실행 | `GLASSLET_STATE_DIR`/`GLASSLET_CONFIG_DIR`가 있으면 그 아래. 실제 로그를 건드리지 않는다. |

파일은 앱마다 하나: `calc.log`, `memo.log`, `day.log`, `todo.log`, `clock.log`, `cli.log`. 앱별 파일이면 프로세스 사이 잠금이 필요 없다.

## 4. 형식과 크기

- 한 줄 한 사건, 사람이 읽는 글: `2026-12-08T20:31:05+09:00 ERROR day sync: Google sign-in: network: native-tls: unable to find …`
  - 시각(현지 시간대 포함), 수준, 앱, 모듈 경로, 메시지. JSON은 쓰지 않는다(읽을 사람이 기현님).
- 시작할 때 한 줄: 버전, 커밋, OS·버전, 렌더러(FemtoVG/소프트웨어), 백엔드(winit/Qt), 언어. 문제 보고에 꼭 필요한 맥락이다.
- 회전: 파일이 **512 KB**를 넘으면 `day.log` → `day.log.1`로 바꾸고 새로 쓴다. 두 개만 둔다(앱당 최대 1 MB, 여섯 앱 6 MB). 시작할 때와 쓰기 전에 크기를 본다.
- 쓰기: `O_APPEND`(Windows `FILE_APPEND_DATA`)로 열고 줄 단위로 `write_all`. 매 줄 flush, fsync는 하지 않는다(panic 줄만 sync).

## 5. 수준

| 수준 | 기본 | 무엇 |
|---|---|---|
| ERROR | 항상 | 사용자가 하려던 일이 실패함: 로그인, 동기화, 저장, 파일 열기, 렌더러 실패 |
| WARN | 항상 | 되살아난 실패: 재시도 후 성공, 렌더러 대체(FemtoVG→소프트웨어), 손상 파일 건너뜀 |
| INFO | 항상 | 시작 한 줄, 동기화 회차 요약(몇 건, 몇 초), 계정 추가/제거(주소 없이) |
| DEBUG | `GLASSLET_LOG=debug`일 때만 | 지금의 `GLASSLET_DEBUG_KEYS`/`_FONTS` 출력. 환경 변수는 `GLASSLET_LOG=debug,keys,fonts` 하나로 모은다. |

디버그 빌드는 지금처럼 stderr에도 같이 쓴다.

## 6. 구현 방식 (권장)

**`log` 파사드 + `glasslet-shell`에 직접 만든 작은 파일 싱크.**

- `log`(0.4)는 이미 모바일 쪽 트리에 있고, 매크로만 있는 아주 작은 크레이트다. 모든 크레이트(`*-core` 포함)가 `log::error!` 등을 쓰고, 실행 파일만 싱크를 단다.
- 싱크는 `glasslet_shell::log` 모듈, 100~150줄: `init(app: &str)`이 파일을 열고 `log::set_logger`, 회전, 시간 표기(`glasslet_shell` 시간 함수 재사용), 마스킹(§7)을 한다.
- **`window` 기능 밖**에 둔다. `glasslet-google`이 이미 `default-features = false`로 shell을 써서 Android에서도 빌드되므로, 같은 모듈을 Android 앱도 쓴다. Android는 logcat 출력(`android_logger`)과 파일을 함께 단다.
- 검토했지만 쓰지 않는 것:
  - `tracing` + `tracing-appender`: 기능은 많지만 크고, 기본 회전이 시간 단위(시/일)뿐이라 크기 회전에는 별도 크레이트(`logroller` 등)가 또 필요하다.
  - `flexi_logger`: 크기 회전·정리를 다 갖췄지만 스레드와 의존성이 딸려 온다. "작다"는 목표에 비해 크다.
  - `simplelog`: 회전이 없다.
  - 우리 요구(두 파일 회전, 마스킹, 앱별 파일)는 직접 만드는 편이 더 작고 단순하다. 구현할 때 `target/release/glasslet-calc` 크기를 전후로 잰다(CLAUDE.md "Size matters").

## 7. 개인정보 (꼭 지킬 것)

- **쓰지 않는다:** 갱신·접근 토큰, 인증 코드, PKCE 값, client secret, 메모·할 일·일정의 제목과 본문, 파일 내용, 이메일 주소.
- 계정은 앱 안의 계정 번호나 해시 앞 6자리로 쓴다(`acct#2`, `acct:3f9a1c`).
- URL은 경로까지만, **쿼리 문자열은 지운다**(`?code=…`, `access_token=…`가 들어갈 수 있다).
- 마스킹은 싱크에서 한 번 더 한다: `Bearer …`, `ya29.`, `1//`(구글 갱신 토큰 접두), `code=`, `refresh_token`, `@`가 든 주소 모양을 `…`로 바꾼다. 호출하는 쪽이 실수해도 파일에는 안 남게 한다.
- 단위 테스트: 마스킹 입력/출력 표, 그리고 실제 오류 문자열 모음(ureq, Google 응답 JSON)으로 회귀 테스트.

## 8. 비정상 종료(panic)

- `std::panic::set_hook`으로 panic 메시지·위치(`file:line`)·스레드 이름을 ERROR로 쓰고 파일을 sync한 뒤 원래 훅을 부른다. `panic = "abort"`여도 훅은 abort 전에 돈다.
- 릴리스는 `strip = true`라 백트레이스에 이름이 없다. 위치(`file:line`)는 남으므로 그것으로 충분하다. 백트레이스 수집은 하지 않는다(크기·시간).
- 다음 시작 때 이전 실행이 panic으로 끝났으면(`<app>.log`에 표시 줄) 앱이 한 번 알린다: "지난번에 비정상 종료했어요. 로그 폴더 열기".
- GPU 드라이버 같은 네이티브 크래시는 panic 훅에 안 잡힌다. Windows는 WER `LocalDumps` 레지스트리로 덤프를 받을 수 있지만 기본으로 켜지 않는다(필요할 때 DEVELOP.md에 방법만 적는다).

## 9. 사용자가 로그를 꺼내는 길

손 입력 부담이 적은 순서로:

1. 설정의 정보(About) 칸에 **"로그 폴더 열기"**, **"최근 오류 복사"**(마지막 ERROR 20줄을 클립보드로). 다섯 앱 공용 부품으로 `glasslet-ui`에 둔다.
2. 오류가 화면에 나올 때(예: 동기화 칸의 "구글 로그인 실패: …") 잘린 문장 옆에 **복사** 버튼. 전문이 복사된다.
3. CLI: `glasslet-cli logs [앱] [--errors] [--tail N]`, `glasslet-cli logs path`.
4. Android: 설정에서 "로그 공유"(공유 시트로 `.log` 파일을 보낸다). 사용자가 직접 고를 때만 나간다.

## 10. 먼저 옮길 곳 (구현 1차 범위 제안)

1. `glasslet_shell::log` 싱크 + panic 훅 + 마스킹과 그 테스트.
2. 여섯 실행 파일과 Android 다섯 앱의 시작에서 `init`.
3. `glasslet-google`·`glasslet-drive`·각 `*-sync`의 오류 경로를 `log::error!`/`warn!`으로(동기화 `last_error`는 UI용으로 그대로 두고, 로그에는 매번 남긴다).
4. 흩어진 `eprintln!`을 수준에 맞게 바꾸고, `GLASSLET_DEBUG_*`를 `GLASSLET_LOG`로 합친다(기존 변수도 당분간 읽는다).
5. 설정의 "로그 폴더 열기"·"최근 오류 복사", CLI `logs`.

검증: 각 플랫폼에서 일부러 실패를 만들어(잘못된 프록시, 읽기 전용 폴더) 파일에 전문이 남고 토큰이 없는지 확인한다. Windows는 win11 VM, Android는 에뮬레이터.

## 11. 정한 것 (권장값으로, 바꾸기 쉬움)

- 보관 크기: 앱당 1 MB(512 KB × 2).
- 비정상 종료: 팝업 없이 설정 칸에 "지난 실행: 비정상 종료됨 (로그 참고)"만 보인다.
- macOS: `~/Library/Logs/glasslet`.
- CLI는 stderr에 로그를 겹쳐 쓰지 않는다(`--json` 오류가 stderr로 나가므로). 앱의 디버그 빌드만 stderr에도 쓴다.
