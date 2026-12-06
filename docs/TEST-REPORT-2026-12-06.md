# 전 플랫폼 시험 (2026-12-06)

devel `45bfb64`를 그대로 떠서 Linux, Windows VM, Android 에뮬레이터에서 다섯 앱을 돌려 봤다. 고친 것은 그 위에 커밋했다. 기준은 [PHILOSOPHY.md](PHILOSOPHY.md)와 [UI-CHECKLIST.md](UI-CHECKLIST.md)다.

## 결과

| | Calc | Memo | Clock | Day | Todo | CLI |
|---|---|---|---|---|---|---|
| 단위 시험 (`cargo test --workspace`) | 통과 | 통과 | 통과 | 통과 | 통과 | 통과 |
| Linux, headless sway, Qt | 통과 | 고친 뒤 통과 | 통과 | 통과 | 통과 | 통과 |
| Linux, 깨끗한 Ubuntu 26.04 컨테이너에 deb 설치 (Qt offscreen) | 실행됨 | 실행됨 | 실행됨 | 실행됨 | 실행됨 | 통과 |
| Windows 11 VM (x86_64-pc-windows-gnu) | 통과 | 통과 | 통과 | 통과 | 통과 | 해당 없음 |
| Android 에뮬레이터 (API 35, x86_64) | 고친 뒤 통과 | 통과 | 고친 뒤 통과 | 앱 없음 | 앱 없음 | 해당 없음 |

모든 시험은 빈 `GLASSLET_CONFIG_DIR`·`STATE_DIR`·`DATA_DIR`·`SECRETS_DIR`·`MEMO_DIR`에서 했다. 구글 로그인과 동기화는 누르지 않았다.

## 무엇을 해 봤나

- **Linux (headless sway)**: 다섯 앱을 한꺼번에 띄워 죽는 앱이 없는지 봤다. Calc `12*3` → 36, Todo `n`으로 할 일 추가 → `tasks.json`에 저장, Day `c`로 일정 추가 → `.ics` 파일 생성, Memo `Ctrl+N` → 새 md 파일. CLI는 `calc`, `day quick/add/ls`, `todo add --parse/ls`를 돌렸다.
- **Windows VM**: 다섯 exe를 로그인한 사용자 세션에서 띄우고 창마다 화면을 떴다. Calc 계산, Todo 할 일 추가와 저장을 확인했고 stderr는 다섯 앱 모두 비어 있었다.
- **Android 에뮬레이터**: Calc 탭 입력 `12×3=` → 36, 뒤로 가기 1번은 팁 닫기, 2번은 앱 나가기. 홈 → 강제 종료 → 다시 열어도 결과가 남았다. Memo `+` → 글자 입력 → 뒤로 → 목록에 새 메모. Clock 1분 타이머를 켜고 앱 프로세스를 죽였는데도 1분 뒤 알람 알림이 떴고, 다시 열면 울리는 화면(다시 알림, 끄기)이 나왔다. 접근성 트리에 단추 이름이 있다.

## 고친 것

| 커밋 | 무엇이 문제였나 | 고친 방법 |
|---|---|---|
| a4d1431 | Android Calc·Clock이 빌드되지 않았다. 데스크톱 `main.rs`가 설정 동기화 크레이트를 쓰게 됐는데(dd3b694) 휴대폰 쪽 Cargo.toml에는 넣지 않았다 | Memo 휴대폰판처럼 `glasslet-settings-sync`를 rustls로 넣었다 |
| b1cfcb0, 77cc595 | 시작할 때 다시 뜬 메모는 한 번 클릭하기 전까지 `Ctrl+N`, `Ctrl+E` 같은 키를 받지 않았다. 키보드로만 쓰는 사람에게는 앱이 먹통이다. Qt와 winit 둘 다 같았다 | 메모 창을 만들 때 키 받는 자리에 초점을 둔다. 보드 위 메모도 같은 길을 탄다. 휴대폰은 창을 하나 나눠 쓰니 예전대로 둔다 |
| 9c33156 | deb, rpm, Flatpak, Snap, MSI 어디에도 Day와 Todo가 없었다 | 실행 파일, desktop 파일, AppStream 파일, MSI 바로 가기를 넣었다. deb는 다시 만들어 두 실행 파일이 들어간 것을 확인했고, MSI·Flatpak·Snap은 여기서 만들어 보지 않았다 |

## 남은 것

- `glasslet-cli memo`는 아직 `sync`만 있다. 철학 3번(에이전트도 같은 기능을 쓴다)에 맞추려면 메모 목록·읽기·쓰기가 필요하다.
- Android 휴대폰판 Calc의 시작 팁이 `Ctrl+1` 같은 데스크톱 키를 안내한다. 휴대폰에서는 의미가 없다.
- Windows에서 한글 IME 조합, 실제 구글 계정 동기화, 실기기(A35) 확인은 이번에 하지 않았다.
- gofu에서 만든 실행 파일은 GLIBC 2.43을 요구해서 Ubuntu 24.04와 Debian 13에서는 GUI 앱이 뜨지 않는다(CLI는 뜬다). 배포판은 CI가 Ubuntu 22.04에서 만드니 문제없지만, deb의 `Depends: libc6`에 버전이 없어서 새 시스템에서 만든 deb는 옛 시스템에 설치는 되고 실행만 실패한다. Ubuntu 26.04에서는 의존성이 다 풀리고 다섯 앱이 6초 동안 죽지 않고 떠 있었다.
