# Glasslet 모바일 설계 (설계만, 구현 없음)

2026-12-03. 기현님이 정한 방향(코디네이터 경유): 데스크톱의 Rust core 크레이트를 다시 쓰고, UI는 Slint, **Android 먼저, iOS는 나중**, 앱 다섯 개가 아니라 **탭이 있는 "Glasslet" 앱 하나**, 터치 우선으로 다시 그림(여러 창·항상 위·오른쪽 클릭 없음), OS 위젯과 알림은 얇은 네이티브 덧대기(shim), 동기화는 Memo와 같은 **구글 드라이브 `appDataFolder`**(같은 Google Cloud OAuth 프로젝트), 글래스는 싸게 흉내 낸다.

표기: **확인**은 출처를 읽었거나 소스로 대조한 것, **미확인**은 아직 아무도 본 적 없는 것. 미확인을 ✓로 적지 않는다(UX-GUIDELINES §7). 판 3(검토 반영, §16).

**가장 큰 위험은 데이터 유실이고, 그다음은 접근성이다.** 휴대폰은 데스크톱보다 유실 길이 많다: OS가 앱을 아무 때나 죽이고, 백업에서 옛 상태를 되살리고, 앱을 지우면 데이터도 지운다. 이 문서의 규칙 대부분은 그 길을 막으려고 있다.

---

## 0. 한 장 요약

- **새 크레이트 하나:** `glasslet-mobile` — Android `cdylib` **하나**에 Slint 화면(`android_main`)과 UI 없는 JNI 진입점(알람·알림 액션·위젯·인텐트·동기화)을 함께 둔다. `.so`를 둘로 나누면 core·std가 두 번 링크되고(크기), 정적 상태가 둘이 되어(임시 파일 번호, 시간대 캐시) 같은 파일을 둘이 쓴다(§6.1).
- **"core 그대로"는 반만 맞다.** core의 계산 로직은 그대로지만 저장 쪽에 고칠 곳이 있다(§3): `glasslet-shell`의 경로 초기화·잠금·비밀·밝기, clock-core와 reminders의 "다시 읽고 고쳐 쓰기", TLS 선택. 대부분 데스크톱(GUI+CLI 동시 쓰기)에도 이로운 고침이다.
- **Kotlin은 얇게, 그러나 Activity는 여럿:** 주 화면만 Slint `NativeActivity`. 알람 울림 화면·공유 받기·구글 로그인 결과 받기는 작은 Kotlin Activity, 알람 소리·진행 중 타이머는 Kotlin 포그라운드 서비스. 판단·계산·파일 쓰기는 전부 Rust(JNI).
- **0단계 실측 여섯(가부 결정, §13):** ① 접근성·한글(glasslet-ui 부품으로) ② `appDataFolder` 공유 ③ jiff 시간대 ④ 실기기 알람 사슬(도즈·잠금 화면·재부팅) ⑤ 뒤로 가기 ⑥ 크기·렌더러. ①이 상한 안에 안 되면 모바일 UI는 Compose로 간다(D2).
- 열린 결정 20개, 각각 추천(§14). 먼저 필요한 답: **D1 기현님이 휴대폰을 무엇으로 조작하는가**, **D13 쓸 기기와 Android 판**.

### 0.1 정해진 방향에서 달라진 것 (기현님 확인 필요)

| 정해진 방향 | 이 설계 | 왜 |
|---|---|---|
| core 크레이트 그대로 | 계산 로직은 그대로. **저장 쪽은 고침**: clock-core·reminders "잠금 안에서 다시 읽고 고쳐 쓰기", shell 경로 초기화·잠금(`flock`)·폴더 fsync·비밀·밝기, google·sync 크레이트 TLS와 토큰 주입 | 휴대폰은 화면·알림·동기화가 동시에 같은 파일을 쓴다. 고치지 않으면 알림의 "완료"가 사라진다. 대부분 데스크톱에도 있는 문제다(특히 `DirLock` 30초) |
| UI는 Slint | 주 화면은 Slint. **알람 울림 화면·공유 받기·로그인은 작은 Kotlin 화면** | 잠금 화면 위에 메모가 보이면 안 되고, 냉시작이 빨라야 하며, Slint의 한 `NativeActivity`로 여러 Activity를 다루는 근거가 없다 |
| UI는 Slint | **접근성 실측이 실패하면 모바일 UI만 Compose**(D2) | 시스템 접근성은 이 사용자에게 필수, Slint Android 접근성 근거를 못 찾음 |
| 위젯·알림은 얇은 덧대기 | 그대로, 다만 알람 소리·타이머는 Kotlin 포그라운드 서비스 | Android가 그 일을 Receiver에 10초만 준다 |

---

## 1. 범위

| 넣음 | 안 넣음(1차) |
|---|---|
| 탭 다섯: Memo · Todo · Day · Clock · Calc | 여러 창, 항상 위, 창 위치, 코르크 보드의 자유 배치 |
| 각 탭의 핵심 화면(목록·보기·편집) | 데스크톱 트레이, 전역 단축키 |
| 알람·리마인더 알림, 위젯 2종 | 오른쪽 클릭·호버(대신 ⋯ 단추, §8) |
| 드라이브 동기화(Memo), Day 캘린더 동기화, 내보내기 | iOS(§12, 2차) |
| 공유 받기·인텐트·`ContentProvider`·앱 바로가기(에이전트 진입점) | 태블릿 전용 배치 |

---

## 2. UI 기술: Slint on Android

### 2.1 지금 상태 (문서 확인, 2026-12-03)

판 번호가 붙은 **1.19.0 문서**(`releases.slint.dev/1.19.0/…`)와 CHANGELOG로 확인했다. 우리 저장소는 1.19.1 + Glasslet 패치(`vendor/slint`)다. 문서에 적힌 것과 실제로 도는 것은 다르므로 동작은 0단계에서 본다.

- Android 백엔드 `i-slint-backend-android-activity`(android-activity 크레이트, `NativeActivity` 기반). Slint 1.3부터, 1.5에서 배포 경로 정리. 1.19.0 문서: **"API 26(Android 8.0)이 Slint Android 백엔드의 최소"**, 예제 targetSdk 35. 빌드는 `cargo-apk2` 또는 **`cargo-ndk` + Gradle**(Kotlin 코드를 넣으려면 이쪽). 1.13에 **`Key.Back`(Android 뒤로 키)** 추가. 출처: [Slint 1.19.0 Android 문서](https://releases.slint.dev/1.19.0/docs/slint/guide/platforms/mobile/android/), CHANGELOG.
- 1.15(2026-02): Android·iOS 안전 영역과 가상 키보드 영역. 출처: [1.15 블로그](https://slint.dev/blog/slint-1.15-released).
- iOS: 1.12(2025-06) 기술 미리보기 → 1.18.1 "Metal 대신 소프트웨어로 그리던 문제 수정, 120Hz" → 1.19.0(2026-11-16) C++ API에 iOS 추가. 1.19.0 문서는 "Rust나 C++ 앱을 iOS로 크로스 컴파일해 iPhone·iPad·시뮬레이터에서 실행", 구현은 winit + Skia(Metal), macOS·Xcode 필요, iOS 27은 UIKit scene 생명주기를 요구한다고 적는다("미리보기" 표기 없음). 출처: [Slint 1.19.0 iOS 문서](https://releases.slint.dev/1.19.0/docs/slint/guide/platforms/mobile/ios/), [CHANGELOG](https://github.com/slint-ui/slint/blob/master/CHANGELOG.md).
- 1.12: "Android: 포커스가 바뀌면 조합 중 글자 확정"(CHANGELOG). 그 밖에 Android IME가 어느 경로(`NativeActivity`의 무엇)로 들어오는지, 한글 조합이 줄 안에서 되는지는 미확인.
- **Android 접근성 트리를 내보낸다는 근거는 1.3~1.19 CHANGELOG와 문서에서 찾지 못했다(미확인).** 데스크톱 Slint는 AccessKit을 쓰지만 우리 Linux는 지금 Qt 백엔드라 그 경험도 Android에 옮겨지지 않는다.

### 2.2 우리 패치

- `vendor/slint`의 패치는 `i-slint-common`·`i-slint-core`·`i-slint-compiler` 셋에 걸쳐 있다(StyledText `byte-offset-at`, `raw_text`). `[patch.crates-io]`가 이 셋을 바꾸므로 Android 백엔드 크레이트도 정확히 1.19.1이어야 컴파일된다. 컴파일, 그리고 패치한 좌표 계산이 Android 화면 밀도에서 맞는지 **미확인**.
- `vendor/winit`·Qt 백엔드 패치는 Android와 무관(Android는 winit을 쓰지 않음). iOS는 winit을 쓴다 → 2차 때 우리 winit 패치와의 관계를 본다.

### 2.3 가부 실측 ①: 접근성과 한글 — 기한이 있는 문

규칙 "시스템 접근성 먼저, 앱 안 대체물 금지"는 모바일에서 **TalkBack, 스위치 접근, 음성 접근, 글자 크기, 애니메이션 끄기**가 앱에 닿아야 한다는 뜻이다.

- 시험은 Slint 예제가 아니라 **glasslet-ui의 직접 그린 부품**(단추·목록 행·탭 막대·편집 칸)으로 만든 작은 화면으로 한다. 판정은 눈이 아니라 `adb shell uiautomator dump`로 노드가 있는지, 이름(`accessible-label`)이 붙는지로.
- 항목: TalkBack이 단추 이름을 읽음 · 스위치 접근이 단추를 하나씩 짚음 · 음성 접근 "번호 보기"에 잡힘 · Gboard·삼성 키보드 한글이 줄 안에서 조합 · 조합 중 앱을 떠나도 글자가 남음 · 시스템 글자 크기 200%(§8.2) · 키보드 연결/해제·다크 전환·글자 배율 변경 때 Activity가 다시 만들어져도 상태 유지.
- **실패하면(D2):** Slint 위에 Android 접근성 다리(`AccessibilityNodeProvider`)를 다는 것은 작은 패치가 아니라 UI 프레임워크 수준의 일이고 Slint 판을 올릴 때마다 다시 맞춰야 한다. 그래서 **상한을 두고**(에이전트 작업 시간으로 이틀: 단추·목록·편집 칸이 TalkBack·스위치 접근에 잡히는 데까지), 넘으면 모바일 UI만 Jetpack Compose로 가고 Rust core를 JNI로 부른다("Logic only in core"는 그대로). 이때 데스크톱 Slint 화면은 그대로다.

---

## 3. 크레이트: 무엇이 그대로이고 무엇을 고치나

Android 타깃(`aarch64-linux-android`)이 이 PC에 없어 `cargo check`는 하지 않았다. 아래 "확인"은 소스와 Cargo.toml을 읽고 대조한 것, 컴파일은 전부 미확인.

| 크레이트 | 판단 | 할 일 |
|---|---|---|
| `glasslet-cal-core` | 그대로 | serde_json뿐(확인) |
| `glasslet-calc-core` | 그대로 | bigdecimal, serde_json, shell(`window` 끔)(확인) |
| `glasslet-memo-core` | 로직 그대로, **경로 입력** | `data_root()`는 `GLASSLET_MEMO_DIR` → 설정의 `data_dir` → `XDG_DATA_HOME`/`HOME` → `"."` 순(확인). Android엔 HOME이 없어 `"."`(쓸 수 없음)로 떨어진다 → shell `paths::init`(아래)을 따르게 |
| `glasslet-todo-core` · `glasslet-day-core` | 로직 그대로, **기능 추가** | jiff 기능에 `tzdb-concatenated`가 **없다**(확인). Android는 zoneinfo 폴더가 아니라 이어 붙인 tzdata 파일이라 지금 설정으론 시간대를 못 읽는다. 시간대를 못 찾으면 UTC로 떨어져 알람이 9시간 어긋날 수 있다(동작은 미확인). → 모바일 크레이트에서 jiff `tzdb-concatenated`(또는 `tzdb-bundle-always`)를 켠다(Cargo 기능 합집합이라 core 코드는 그대로). 0단계 ③에서 `Asia/Seoul` 왕복 시험 |
| `glasslet-clock-core` | 위와 같음 + **저장 고침** | `save_alarms`는 디스크를 다시 읽지 않고 통째로 덮는다(확인). 화면과 알림 액션("10분 뒤")이 겹치면 한쪽이 사라진다 → **잠금 안에서 다시 읽고 고쳐 쓰기** 함수 추가. 다음 알람 계산은 `Schedule::build`·`first`·`all`(확인)을 그대로 쓴다 |
| `glasslet-shell` (`window` 끔) | **여섯 곳** | ① **`paths::init(roots)`**: 환경 변수로 폴더를 주면 `is_scratch()`가 참이 되어 알림·자동 시작이 꺼지고(확인), Rust 2024에서 다중 스레드 중 `set_var`는 `unsafe`다. 그래서 명시 초기화 함수를 두고, Android에서 초기화 없이 경로를 부르면 실패시킨다 ② `secrets`: Android가 `cfg(all(unix, not(macos)))`에 걸려 `secret-tool`을 부른다(확인) → Android 구현(Keystore로 감싼 값) ③ **`look`이 `cfg(feature="window")`에 잠겨 있고** 프로세스당 앱 하나(`static APP`, `STATE`)를 가정한다(확인) → 밝기 상태를 앱 이름별로 들도록 고쳐 탭마다 밝기가 되게, 창 없이도 쓰이게 ④ `DirLock`: 잠금 파일이 30초를 넘으면 **잡은 쪽이 살아 있어도** 오래된 것으로 보고 지운다(확인, `is_stale_lock`). memo-sync·day-sync는 한 회차 동안(네트워크 요청 포함) 이 잠금을 쥔다(확인, `service.rs`). 휴대폰의 느린 동기화는 30초를 쉽게 넘는다 → `flock`(커널 잠금, 프로세스가 죽으면 저절로 풀림)으로 바꾼다. **데스크톱에도 있는 버그**다 ⑤ `write_atomic`은 임시 파일을 `sync_all`한 뒤 이름을 바꾸지만 **폴더는 sync하지 않는다**(확인) → 이름 바꾼 뒤 폴더 `sync_all` 추가(강제 재부팅 때 이름 바꾸기가 사라지지 않게; 검토 하나는 "fsync 없음"이라 했으나 소스와 다름) ⑥ `reminders::open`/`app_exe`는 실행 파일을 띄우고 `export_dir`는 HOME을 본다(확인) → 모바일에선 쓰지 않고 JNI 쪽 대응으로 |
| `glasslet-shell::reminders` | 그대로 쓰되 **저장 고침** | `save`는 폴더 잠금을 잡지만 호출자가 가진 목록으로 통째로 덮는다(확인). 잠금이 쓰기 순간만 막고 "읽은 뒤 바뀜"은 못 막는다 → clock-core와 같은 "잠금 안에서 다시 읽고 고쳐 쓰기" |
| `glasslet-google`(이미 커밋 `f4ca532`) · `glasslet-day-sync` · `glasslet-memo-sync`(`5fd6169`) | **고쳐야 함** | ① `ureq` `native-tls`가 조건 없이 박혀 있고 `http.rs`도 `TlsProvider::NativeTls`를 직접 쓴다(확인) → `tls-native`/`tls-rustls` 기능으로 나누고 모바일은 rustls + `rustls-platform-verifier`(앱 시작 때 JNI로 `Context` 초기화가 필요; 빠지면 모든 HTTPS 실패) ② 클라이언트가 갱신 토큰을 들고 직접 `refresh`한다(확인) → **`AccessTokenProvider` 트레이트**로 주입(데스크톱 = 지금처럼 갱신 토큰, Android = Kotlin `AuthorizationClient`가 준 접근 토큰). 회차 중 401이면 한 번 새 토큰, 또 실패면 회차를 멈춘다(§7.2) |
| `glasslet-ui` | **부품 추가 + 글자 배율** | 터치 부품(§8.3), 글자 크기 토큰에 시스템 글자 배율을 곱하는 전역(§8.2) |
| 각 데스크톱 앱 크레이트 | 안 씀 | 창·트레이 전제. 앱 크레이트에 숨은 상태 로직이 있으면 core로 올린다 |

---

## 4. 앱 하나, 탭 다섯

- 앱 이름 "Glasslet". 패키지 이름은 나중에 못 바꾼다(D14).
- 아래 탭 막대: **Memo · Todo · Day · Clock · Calc**(순서는 D3). 마지막 탭과 각 탭의 화면·스크롤을 기억한다. 탭 전환은 `Motion.move` 미끄러짐(움직임 줄이기면 페이드).
- 탭마다 데스크톱 앱의 첫 화면 하나를 모바일 모양으로:
  - Memo: 목록(검색·초성) → 메모 한 장. 편집은 **보기/원본 편집 분리**를 추천(D16): 데스크톱처럼 렌더된 글을 눌러 그 자리에서 고치는 것을 터치 선택 손잡이·돋보기·한글 조합과 함께 직접 그린 `StyledText` 위에 만드는 것은 어렵고 위험하다. 보드는 "폴더" 목록으로.
  - Todo: 오늘/목록, 빠른 추가 줄, 완료 체크.
  - Day: 아젠다가 첫 화면, 월 보기는 위 단추. 주·4일은 가로 모드에서.
  - Clock: 알람 목록, 타이머, 세계 시각.
  - Calc: 키패드 + 기록. 세로는 데스크톱 Calc 배치, 가로면 공학 키.
- 같은 앱이라 탭 사이 연결(Clock "메모로 보내기", Todo 마감의 Day 표시)은 화면 이동으로.

---

## 5. 모양: 글래스를 싸게, 틴트 여섯, 탭마다 밝기

- **글래스는 그린다.** 반투명 채움 + 그라데이션 + 원형 빛 번짐 하나. 블러·실시간 셰이더 없음, 정지 화면에서 다시 그리지 않음(배터리).
- **배경화면 비침**(`windowShowWallpaper`): 앱 뒤로 홈 배경화면이 보여 데스크톱의 진짜 투명 창과 비슷하다. 하지만 공짜가 아니다: EGL 표면이 알파(RGBA8888, `PixelFormat.TRANSLUCENT`)여야 하고 매 프레임 배경과 섞는 비용이 들며, 제조사에 따라 전환 때 깜빡일 수 있다. Slint Android 표면이 알파를 내는지 미확인. → **기본은 끔, 설정에서 켬**(D11), 0단계 ⑥에서 함께 잰다.
- 낮은 불투명도의 글자 판(`Look.plate`)과 대비 4.8 목표 그대로.
- **틴트 여섯** 그대로(`glasslet_shell::tint::TINTS`, `Tints.all`). 탭마다, 메모마다 틴트. 동기화돼도 같은 이름이라 같은 색.
- **밝기는 탭마다 자동/라이트/다크**(`<app>/look` 파일 그대로). 자동은 Android 시스템 다크 테마(`uiMode`)를 따른다 → shell `look` 고침(§3 ③).
- 위젯·알림·Kotlin 화면의 색도 `Look`·`Tints`에서 나와야 한다("색은 Look에서만"). Android 색 리소스를 손으로 적지 않고 **빌드 때 `tint.rs`·`base.slint`에서 만든다.**
- 아이콘: 남은 틴트 grey(D9).

---

## 6. 백그라운드 진입점: 로직이 Kotlin으로 새지 않게

### 6.1 한 프로세스, `.so` 하나, 쓰는 사람 규칙

- 주 화면(`NativeActivity`, `android_main`)과 JNI 진입점은 **같은 `libglasslet_mobile.so`**. JNI 진입점은 Slint·GL을 깨우지 않는다(화면이 없을 때 위젯 갱신이 GL을 올리면 안 됨).
- **초기화는 `Application.onCreate`에서 한 번.** Android는 Activity·Receiver·Service·Worker·`ContentProvider`·위젯 중 무엇으로 프로세스가 깨든 그 전에 `Application.onCreate`를 부른다(`ContentProvider.onCreate`만 그보다 먼저라, 그 안에서는 첫 호출 때 초기화). 여기서 JNI `init(filesDir, noBackupFilesDir, deviceProtectedDir, 언어, Context)`가 `paths::init`, rustls 인증서 검증기, Keystore 비밀 저장을 준비한다. `android_main`에 두면 화면 없는 진입점이 빠진다.
- 같은 프로세스여도 **다른 스레드에서 동시에** 돈다(화면 스레드, Receiver, WorkManager). 그래서:
  1. 모든 쓰기는 폴더 잠금(`flock`, §3 ④) 안에서 **다시 읽고 고쳐 쓴다.** 메모리의 옛 목록으로 파일을 덮지 않는다(Memo·Todo는 이미 재확인함; clock·reminders 고침).
  2. 화면은 `onResume`과 "다른 쪽이 썼다" 신호(JNI 쪽이 쓴 뒤 화면 스레드에 알림)에 다시 읽는다.
  3. 편집 중인 메모를 저장하려는데 디스크가 그사이 바뀌었으면(`write_checked`가 거절) 편집본을 **충돌 사본**으로 남기고 알린다. 어느 쪽도 버리지 않는다.
- **저장 시점:** 편집은 0.5초 묶어 원자적 저장(+fsync). `onPause`에서는 ① IME 조합 중 글자를 먼저 확정하고 ② 저장이 끝날 때까지 기다린다(`onPause`가 돌아가면 OS가 언제든 프로세스를 얼린다; android-activity는 Pause를 다른 스레드로 넘기므로 화면 스레드에서 끝남을 기다리는 장치가 필요 — 미확인, 0단계 ①).

### 6.2 진입점 표

| 진입점 | Android 장치 | Rust(JNI)가 하는 일 |
|---|---|---|
| 알람 예약 | Clock 알람만 `AlarmManager.setAlarmClock`. Day·Todo 리마인더는 `setExactAndAllowWhileIdle`(상태바 "다음 알람" 자리를 리마인더가 차지하지 않게) | `Schedule::build`로 **다음 N개(예: 48시간 또는 20개)**를 계산해 돌려줌. Kotlin은 받은 목록으로 전부 다시 예약(멱등) |
| 다시 예약하는 때 | 앱 열 때, 데이터 바뀔 때, `BOOT_COMPLETED`, **`LOCKED_BOOT_COMPLETED`**, `MY_PACKAGE_REPLACED`, `TIMEZONE_CHANGED`, `TIME_SET`, 알람이 울린 뒤 | 같은 계산. "울린 뒤 하나 예약"에만 기대지 않는다(Receiver가 죽으면 사슬이 끊김) |
| 잠금 해제 전 재부팅 | Direct Boot: 일반 저장소(`filesDir`)를 못 읽음 | 예약할 때마다 **다음 알람 표 사본**을 기기 보호 저장소(device-protected)에 따로 씀. 잠금 전엔 그 사본으로만 울림. 알람 내용 외의 데이터는 거기 두지 않음 |
| 알람 울림 | Receiver → **Kotlin 포그라운드 서비스**(소리·진동, `USAGE_ALARM`, `foregroundServiceType`) + 전체 화면 알림 → **Kotlin 알람 Activity**(잠금 화면 위, 큰 단추 둘) | 울릴 항목 내용·이름 반환, 끄기/다시 울림 처리 |
| 진행 중 타이머 | 포그라운드 서비스 + 진행 알림 | 남은 시간 계산(clock-core) |
| Day·Todo 리마인더 | 알림(높음) | shell `reminders` 파일에서 다가오는 것 |
| 알림의 "완료"·"10분 뒤" | Receiver(`goAsync`, 10초 안) | todo-core 완료 / clock-core 다시 울림 — 데스크톱과 같은 함수, 잠금 안에서 |
| 위젯 갱신 | `AppWidgetProvider.onUpdate`, 자정·데이터 변경 때 | 스냅샷을 그 자리에서 **다시 계산**해 반환(앱이 죽어 있어도 낡지 않게). 파일 스냅샷은 실패 때의 예비 |
| 공유 받기·인텐트·`PROCESS_TEXT` | 작은 Kotlin Activity(화면 없음 또는 작은 시트) | 새 메모/할 일, 계산 — CLI와 같은 함수(§9) |
| 주기 동기화 | WorkManager 주기 작업(최소 15분, 네트워크 조건) | memo-sync·day-sync 한 회차. 취소 신호를 받으면 다음 요청 전에 멈춤(블로킹 요청은 끝까지 가므로 회차가 중간 실패에 안전해야 함 — MEMO-SYNC의 "k번째 요청 실패" 시험이 이것) |

### 6.3 권한 (Android 판별)

- 정확한 알람: API 33+ `USE_EXACT_ALARM`(시계·캘린더 앱 용도, 설치 때 부여), **API 31–32는 `SCHEDULE_EXACT_ALARM`**(사용자 허용, 꺼질 수 있음 → 꺼지면 앱이 알리고 설정으로 안내). 출처: [Android 14 정확한 알람](https://developer.android.com/about/versions/14/changes/schedule-exact-alarms), [알람 예약](https://developer.android.com/training/scheduling/alarms). Play에 낼 때 메모·계산기가 섞인 앱이 "알람 앱" 자격으로 심사를 통과할지는 미확인(D5).
- 전체 화면 알림: **`USE_FULL_SCREEN_INTENT`**. AOSP 문서: Android 14에 설치되는 앱은 기본으로 켜져 있고, **Play 스토어가 설치 때** 통화·알람 기능이 없는 앱에서 거둔다. 13 이하는 계속 켜짐. 그러니 사이드로드는 기본 켜짐으로 읽히지만 제조사·사용자가 끌 수 있다. `canUseFullScreenIntent()`로 확인하고 안 되면 설정 화면(`ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT`)으로 안내, 그동안은 헤드업 알림으로 울림. 출처: [AOSP 전체 화면 인텐트 제한](https://source.android.com/docs/core/permissions/fsi-limits).
- 알림: API 33+ `POST_NOTIFICATIONS`(사용자 동의). 거부되면 알람 탭에 경고 띠.
- 배터리 최적화·제조사 절전: 앱 안에서 우회하지 않는다. 알람이 늦었던 기록이 있으면 시스템 설정으로 안내만(UX §0-2와 같은 정신).

---

## 7. 동기화 (모바일에서 다른 것만)

Memo 엔진·드라이브 모양·묘비·충돌·안전 장치는 [MEMO-SYNC-DESIGN.md](MEMO-SYNC-DESIGN.md)(커밋 `5fd6169`)를 그대로 따른다. 여기 다시 적지 않는다. 아래는 모바일에서 **달라지는 것**과 그 문서에 **더해 달라고 할 것**이다.

### 7.1 무엇이 어디로

| 탭 | 동기화 | 상태 |
|---|---|---|
| Memo | 드라이브 `appDataFolder`, MEMO-SYNC 엔진 | 엔진 있음 |
| Day | `day-sync`: 구글 캘린더 API, 그리고 CalDAV(iCloud·네이버 등, 앱 비밀번호) | 데스크톱 구현 있음. 모바일 1차에 CalDAV를 넣을지 D15 |
| Todo · Clock · Calc | **설계 없음** | D7. 파일 하나(JSON)라 파일 단위 충돌은 쓸모없는 사본만 만든다 → **항목 단위 병합**을 따로 설계해야 한다 |

### 7.2 로그인과 토큰 (가부 실측 ②)

- 데스크톱의 루프백 리디렉트는 모바일에서 폐기됐다(Fable 검토가 읽은 출처, 직접은 미확인: [루프백 이전 안내](https://developers.google.com/identity/protocols/oauth2/resources/loopback-migration)). 구글은 2023-10부터 새 Android 클라이언트의 맞춤 URI 스킴도 기본으로 막았다(확인: [구글 블로그](https://developers.googleblog.com/pt-br/improving-user-safety-in-oauth-flows-through-new-oauth-custom-uri-scheme-restrictions)). 그래서 Android는 **`AuthorizationClient`**(Google Play 서비스)로 범위를 받는다. 같은 Cloud 프로젝트에 Android 유형 클라이언트(패키지 이름 + 서명 SHA-1)가 필요하다. 출처: [Android 권한 부여](https://developer.android.com/identity/authorization).
- **`appDataFolder`가 Android 클라이언트와 데스크톱 클라이언트 사이에 공유되는가: 미확인.** 공식 문서는 "앱만 접근"이라고만 하고 커뮤니티 답이 엇갈린다([appdata 문서](https://developers.google.com/workspace/drive/api/guides/appdata)). 동기화 설계 전체의 전제라 0단계 ②로 실측: 데스크톱으로 파일 하나 올리고 Android 클라이언트로 같은 계정 `files.list(spaces=appDataFolder)`.
  - 공유되면 계획대로.
  - 안 되면: `drive.file` 범위 + 보이는 "Glasslet" 폴더도 같은 "앱 단위" 의문이 있으니 **같은 실측에서 함께 확인**. 둘 다 안 되면 최후 대안은 드라이브 동기화 대신 **SAF로 고른 폴더에 내보내기·가져오기**(구글 드라이브 앱의 폴더 포함). 데스크톱 쪽 설계도 바뀌므로 MEMO-SYNC와 다시 맞춘다.
- **토큰 규칙:**
  - `AuthorizationClient`는 접근 토큰(약 1시간)을 준다. 앱을 열 때·회차 시작 때 조용히 새로 받는다.
  - UI 없는 Worker에서 "다시 동의가 필요"(`hasResolution`)하면 **회차를 멈추고 "로그인 필요" 알림**. 아무것도 바꾸지 않는다(MEMO-SYNC §3 "로그인이 풀리면 멈춘다"와 같음).
  - 회차 중 401: 토큰 한 번 새로 받아 다시, 또 실패면 멈춤.
  - Play 서비스가 없는 기기: 드라이브 동기화 불가로 표시, 내보내기만.
  - 동의 화면이 "테스트" 상태면 7일마다 다시 로그인(MEMO-SYNC §3) — 같은 Cloud 프로젝트라 모바일도 같다.
  - Day도 같은 원칙: **인증 실패는 "캘린더가 비었다"가 아니다.**
  - Keystore 복호가 실패하면(기기 잠금 방식 변경 등) 비밀을 다시 입력받는다. 지우지 않는다.

### 7.3 백업·복원·삭제 — 유실 길 막기

- **OS 자동 백업:** 옛 상태가 되살아나는 것이 가장 위험하다. 동기화 상태만 빼고 본문을 복원하면, 백업 뒤 드라이브에서 고친 메모가 MEMO-SYNC의 경로 충돌 규칙으로 전부 `(n)` 쌍둥이가 되고, 30일이 지나 지워진 묘비의 메모가 되살아난다. 그래서:
  - **동기화가 켜져 있으면 본문도 백업하지 않는다**(드라이브가 원본). 꺼져 있을 때만 본문을 백업한다.
  - 백업 규칙 XML은 정적이라 "동기화 켜짐"에 따라 바뀌지 못한다(확인: [Auto Backup 문서](https://developer.android.com/identity/data/autobackup)). 런타임에 고르려면 **사용자 `BackupAgent`의 `onFullBackup`에서 `fullBackupFile()`로 넣을 파일을 직접 고른다**(같은 문서에 있는 방식). 이 방식이 클라우드 백업과 기기 간 이전 둘 다에서 불리는지는 미확인 → 0단계. 안 되면 **본문은 늘 백업에서 빼고** D19의 자동 내보내기로 대신한다.
  - 동기화 상태·기기 id(`state/clock/device-id`, reminders 확인 기록의 짝)·잠금·비밀은 **`noBackupFilesDir`**에 둔다(백업 규칙과 상관없이 빠짐).
  - 정적 규칙을 쓰는 부분은 둘 다 적는다: API 31+ `dataExtractionRules`(`<cloud-backup>`와 `<device-transfer>`), API 30 이하용 규칙. 문서가 "31+을 겨냥해도 30 이하용 규칙을 따로 적어야 한다"고 적는다(확인).
  - MEMO-SYNC에 **"복원 뒤 첫 동기화"** 문제를 넘긴다: 추적 표 없이 본문만 있을 때 쌍둥이 사본과 오래된 메모의 부활을 어떻게 피할지. 복원된 파일의 시각은 믿을 수 없으므로 "더 새것"으로 가르지 않는다. 해법은 그 스레드가 엔진 불변식 안에서 정한다.
- **앱을 지우면 데이터도 지워진다.** 
  - 동기화가 꺼진 채 메모·할 일이 쌓이면 한 번 권하고, **내보내기**(zip)를 둔다. 내보내기는 앱 폴더가 아니라 SAF(`ACTION_CREATE_DOCUMENT`)나 공유로 앱 밖에 둔다(앱 폴더에 두면 같이 지워짐).
  - 동기화가 켜져 있어도: **아직 안 올라간 항목 수**를 설정과 동기화 단추에 보이고, 오프라인·로그인 풀림이 길면 알린다. D7 전까지는 "Todo·Clock·Calc는 동기화되지 않음"을 동기화 화면에 분명히 적는다("동기화 켬"을 보고 앱을 지우면 안 되니까).
  - 서명 키를 잃으면 업데이트가 안 되어 재설치 = 데이터 삭제가 된다(D14).
- **안전 장치가 뒤에서 걸리면:** MEMO-SYNC의 대량 삭제 안전 장치에 Worker가 걸리면 회차를 멈추고 알림 → 누르면 앱의 확인 화면("이번 동기화가 메모 N개를 휴지통으로 보냅니다" [진행] [취소]). 뒤에서 혼자 진행하지 않는다.
- 데스크톱+휴대폰 동시 편집: MEMO-SYNC §4의 "올리기 직전 해시 재확인" 틈이 휴대폰 망에서는 더 길다. 틈에 덮인 내용은 드라이브 이전 판(30일)에 남는다는 한계를 그 문서와 같이 적는다.

---

## 8. 터치 우선 다시 그리기 — 스위트 규칙을 모바일로

### 8.1 입력: 조작 방식이 먼저

데스크톱 규칙의 뿌리는 "오른발 마우스, 입의 젓가락"이다. 휴대폰 조작 방식은 **모른다** → D1. 어느 쪽이든 지키는 바닥:

- **모든 동작은 한 번 탭으로 닿는다.** 길게 누르기만, 밀기만, 두 손가락, 끌기, 시간 맞추기가 **유일한 길**인 동작은 없다.
- 누르는 곳은 **48dp 이상**, 8dp 떨어짐.
- 하드웨어 키보드가 붙으면 데스크톱의 한 키 단축키가 그대로 산다(같은 key id를 core로). 고정 키는 Android 접근성의 기능이 닿는지 실측, 앱 안 대체물 금지.
- 스위치 접근·음성 접근으로 모든 단추에 닿는다(§2.3).

### 8.2 UI-CHECKLIST 항목별 대응

| 데스크톱 항목 | 모바일 |
|---|---|
| §1 뒤로 단추, Esc | 화면 위 뒤로 화살표 **와** 시스템 뒤로. 시스템 뒤로 = Esc: 맨 위 것 하나만 닫음 → 팝업 → 편집 → 화면 → 탭 첫 화면 → 앱 뒤로 보냄. Slint는 1.13부터 `Key.Back`을 준다(확인). 다만 targetSdk 35/36에서는 예측형 뒤로가 기본이 되어 그 키가 안 올 수 있다(미확인) → **1차부터** `enableOnBackInvokedCallback`을 명시하고 0단계 ⑤에서 확인 |
| §1 바깥 클릭, 다시 누름, 팝업 하나 | 그대로(바깥 탭) |
| §1 제목 띠 클릭·포커스 잃음 | 해당 없음. 앱이 뒤로 가면 팝업 닫고 저장 |
| §2 오른쪽 클릭 메뉴 | **행마다 ⋯ 단추**(늘 보임) + 길게 누르기(보조) |
| §2 더블클릭 열기 | 한 번 탭 = 열기 |
| §2 여러 개 고르기 | 위 막대 "선택" → 체크 동그라미, "모두 선택", 일괄 동작 막대. 길게 누르기로도 |
| §2 끌기 | ⋯ "위로/아래로" + 손잡이 끌기(보조) |
| §2 호버·툴팁 | 없음. 아이콘 단추는 `accessible-label` 필수 |
| §3 키보드 길, F1 도움말 | 하드웨어 키보드일 때 그대로. 도움말은 설정 안 페이지 |
| §4 글자 크기 200% | Slint `scale_factor`는 화면 밀도(dp)를 따르고 Android 글자 배율(sp, `fontScale`)은 따로다 → JNI로 `fontScale`을 받아 **glasslet-ui 글자 크기 토큰에 곱한다**(모든 글자가 토큰을 써야 함). 200%에서 버튼·행이 늘어나는지 감사 |
| §4 움직임 줄이기 | 시스템 "애니메이션 배율 0"·접근성 "애니메이션 없애기" → `Look.system-reduce-motion`(§8.4) |
| §4 IME | 한글 조합 줄 안, 조합 중 떠나도 확정(§6.1) |
| §5 `@tr`, `strings.tsv`, 날짜 | 그대로(같은 표). 언어 기본값은 시스템 언어 |
| §7 같은 부품, 빈 화면 안내, 지우기 = 휴지통 + 실행 취소 토스트 | 그대로. 토스트는 탭 막대 위 |
| §8 상태 기억, 글 잃지 않음 | 창 위치 대신 **탭·화면·스크롤·편집 중 커서**. 프로세스가 죽은 뒤 다시 열면 같은 화면(§6.1) |

### 8.2.1 Kotlin 화면도 감사 대상

알람 화면, 공유 시트, 위젯, 알림 글, 설정 안내 같은 Kotlin 쪽 표면도 UI-CHECKLIST 목록(§0 "모든 창·페이지·팝업")에 넣는다. 글은 `strings.tsv`에서 빌드 때 Android 문자열 리소스로 만든다(손으로 따로 적지 않음). 움직임 길이·곡선은 `Motion`·`Ease` 값에서 만든 리소스를 쓴다. 색은 §5대로.

### 8.3 `glasslet-ui`에 더할 터치 부품

아래 탭 막대, 위 앱 막대(뒤로·제목·⋯), 행(⋯ + 선택 동그라미), 아래 시트(데스크톱 팝업 메뉴 대신), 떠 있는 + 단추, 선택 모드 막대, 실행 취소 토스트(재사용), 안전 영역 여백. `@glasslet-ui/touch/…`로 나눠 같은 크레이트에. 앱 크레이트에 복사본을 만들지 않는다.

### 8.4 움직임

- `Motion`·`Ease` 토큰 그대로(press 70 · hover 110 · pop 150 · move 220 · calm 280). 시트·페이지 = `move`, 메뉴·토스트 = `pop`.
- 시스템 애니메이션 끔 → `move`·`shift` 0(페이드·색은 남김), 앱 설정 끔 → 전부 0. 데스크톱과 같은 두 단계.
- 손가락을 따라가는 것은 손가락과 같이, 놓으면 `move`로 감속. 튕김 없음.
- 120Hz에서 끊기지 않는지 실측(미확인).

---

## 9. 에이전트 친화: 인텐트·공유·자동화

데스크톱 `glasslet-cli`의 동사와 인자 이름을 그대로 쓴다. 모두 §6의 JNI로 CLI와 **같은 Rust 함수**를 부른다.

- **공유 받기(`ACTION_SEND` text/plain):** "메모로" / "할 일로". 사람이 고른 것이라 늘 열려 있다.
- **글자 선택 메뉴(`ACTION_PROCESS_TEXT`):** 고른 식 → 계산 결과로 바꿔 넣기. 사람이 고른 것이라 늘 열려 있다.
- **자동화(Tasker·MacroDroid·adb):** 맞춤 권한은 쓰지 않는다. 권한을 쓰려면 부르는 앱이 자기 매니페스트에 그 권한을 적어야 하는데 Tasker 같은 앱은 그럴 수 없고, `adb shell`도 그 권한을 갖지 못한다. 대신:
  - 설정 "**자동화 허용**"(기본 끔)을 켜면 **자동화 열쇠**(긴 무작위 문자열)가 생기고, 부르는 쪽이 인텐트 extra `key`(또는 `ContentProvider` URI의 `?key=`)로 함께 보내야 동작한다. 열쇠는 설정에서 복사·다시 만들기. 열쇠 없이 온 요청은 조용히 버리고 횟수만 센다.
  - 쓰기 인텐트(이름은 패키지 이름 D14에 따름, 아래는 자리표시): `….MEMO_NEW`(text, folder), `TODO_ADD`(title, due), `TODO_DONE`(id), `DAY_ADD`, `ALARM_SET`(time, label). 지우기는 1차에 없다.
  - 읽기: **`ContentProvider`**(`/memo`, `/todo`, `/day`) — 같은 열쇠. adb에서 `adb shell content query --uri …`로 읽힌다(에이전트가 기기에서 검증하는 길).
  - 계산: `CALC_EVAL`은 결과를 인텐트 결과와 `ContentProvider` 둘로.
- **딥 링크** `glasslet://memo/<id>`, `glasslet://todo/<id>`: 알림·위젯에서 연다.
- **앱 바로가기:** 새 메모, 할 일 추가, 타이머.

---

## 10. 위젯과 알림

- **위젯 2종(1차):** "오늘"(다음 일정 2 + 오늘 할 일 3, 체크 단추) · "메모 한 장". RemoteViews 목록은 `RemoteCollectionItems`(API 31+)·이하는 `RemoteViewsService`, 행마다 `PendingIntent` 템플릿(미확인, D13의 최소 판에 따라). 색은 빌드 때 Look·Tints에서 만든 리소스(§5).
- 체크 단추 → 알림 액션과 같은 Receiver → 잠금 안에서 todo-core 완료 → 위젯 갱신. 냉시작이 느릴 수 있어 누르는 즉시 체크 모양을 바꾸고(낙관), 실패하면 되돌리고 알림.
- **알림 채널:** 알람(최고, 전체 화면), 리마인더(높음), 동기화 문제(낮음: 로그인 필요, 충돌 사본, 안전 장치). 채널마다 사용자가 끌 수 있다.
- **알람 화면은 Kotlin Activity**(§6.2): 큰 단추 둘을 **탭**(밀어서 끄기 없음). 주 Slint Activity를 잠금 화면 위에 띄우지 않는다(메모가 잠금 화면에 보이면 안 되고, 냉시작이 느리다). 모양은 글래스 흉내를 Kotlin으로 단순하게(같은 틴트·밝기).

---

## 11. 크기·속도·빌드·시험

- 목표: **APK(arm64 하나) 15MB 이하**, 첫 화면 1초 이하(중급 기기). 데스크톱의 FemtoVG +0.67MB는 Linux 수치라 참고만 한다. 렌더러(Android의 FemtoVG GL / Skia)는 0단계 ⑥에서 둘 다 재고 고른다(D10). 글꼴은 시스템 글꼴, 넣지 않는다.
- 빌드: `cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release` → Gradle. CI에 Android 빌드 하나. NDK·SDK는 이 PC에 아직 없다(설치는 착수 때).
- FFI: 수동 JNI + JSON 문자열을 추천(D20). 의존성이 없고 함수가 스무 개 안팎이다. D2로 Compose에 가게 되면 그때 UniFFI를 다시 본다.
- 시험: 에뮬레이터 창 없이(`emulator -no-window`) + `adb shell input`·`screencap`·`uiautomator dump`·`content query`로 헤드리스 sway 시험과 같은 식. **실기기로만 볼 수 있는 것**(도즈·잠금 화면 알람, 재부팅 뒤 알람, 실제 키보드 한글, 접근성 서비스)은 "미확인"으로 남겨 두고 실기기에서 지운다.

---

## 12. iOS (2차) — 지금 정해 둘 것 하나

- Slint iOS는 winit + Skia(Metal)(§2.1). Mac과 Apple 개발자 계정이 필요(D6).
- **iOS에서는 알람·알림이 울릴 때 우리 코드가 돌지 않는다**(알림을 미리 예약해 두면 OS가 울림). 그래서 §6.2를 "울린 뒤 계산"이 아니라 **"다음 N개를 미리 계산해 예약"**하는 모양으로 처음부터 만든다. 그러면 iOS는 같은 Rust 함수의 결과를 `UNUserNotificationCenter`에 넣기만 하면 된다. AlarmKit(iOS 26+) 사용 가능 여부는 미확인.
- 위젯 = WidgetKit(App Group 폴더의 스냅샷), 공유 = Share Extension, 자동화 = App Intents. 로그인 = iOS 유형 클라이언트, `appDataFolder` 공유는 §7.2와 같은 문제.

---

## 13. 단계

| 단계 | 내용 | 끝 조건 |
|---|---|---|
| **0. 실측** | ① 접근성·한글(glasslet-ui 부품, `uiautomator dump`, 2주 기한) ② `appDataFolder`(+`drive.file`) 공유 ③ jiff 시간대·core 크레이트 `cargo check` ④ 실기기 알람 사슬: 도즈, 잠금 화면 전체 화면, 재부팅(잠금 전·후), 앱 업데이트 뒤 ⑤ 뒤로 가기 ⑥ 렌더러·크기·배경 비침 · JNI 진입점이 GL 없이 도는지 | 여섯 다 통과, 또는 해당 결정(D2 등) |
| 1. 뼈대 | `glasslet-mobile` + Gradle, 탭 막대, shell 고침(§3), 터치 부품, 내보내기 | 다섯 탭이 열리고 닫힘, 프로세스를 죽였다 열어도 같은 화면 |
| 2. Memo·Todo + Memo 동기화 | 목록·편집·휴지통·실행 취소, 공유 받기, **드라이브 동기화를 여기서**(폰에만 있는 데이터를 오래 두지 않게) | UI 감사(§8.2), MEMO-SYNC 불변식 시험을 모바일 경로로 |
| 3. 알림 | Clock 알람, 리마인더, 타이머, 알림 액션 | 0단계 ④를 실제 코드로 다시 |
| 4. Day·Clock·Calc 화면, 위젯, Day 동기화 | | UI 감사 |
| 5. Todo·Clock 동기화(D7) | 항목 단위 병합 | 불변식 시험 |
| 6. 배포 | D5대로 | |

---

## 14. 열린 결정 (각각 추천)

| # | 결정 | 추천 | 이유 |
|---|---|---|---|
| **D1** | 기현님의 휴대폰 조작 방식(손가락·입에 문 스타일러스·발·스위치 접근·음성·블루투스 키보드) | **먼저 알려 주세요.** 그동안은 §8.1 바닥을 다 지킴 | 데스크톱 규칙 전부가 조작 방식에서 나왔다 |
| D2 | 실측 ①(접근성·한글)이 실패하면 | 상한(에이전트 작업 이틀) 안에 Slint 다리를 시도, 넘으면 **모바일 UI만 Compose** + Rust core(JNI) | 접근성은 이 사용자에게 선택이 아니다. 다리 유지비가 Slint 판마다 생긴다 |
| D3 | 탭 순서 | Memo · Todo · Day · Clock · Calc(쓰는 빈도로 나중에 바꿈) | 아래 막대 5칸이 권장 상한 |
| D4 | Calc를 탭에 넣나 | 넣음 | core가 있어 싸고 `PROCESS_TEXT`가 쓸모 있다 |
| **D5** | 배포: 직접 APK / Play | **1차는 직접 APK(GitHub 릴리스)**, Play는 안정 뒤. 단 사이드로드 앱은 Android 13+ "제한된 설정"과 전체 화면 알림 기본값이 불리할 수 있어 0단계 ④에서 함께 본다 | Play는 `USE_EXACT_ALARM`·전체 화면 알림 자격 심사가 있고, 메모·계산기 섞인 앱이 알람 앱으로 인정될지 모른다 |
| D6 | iOS 비용(Mac·Apple 계정 연 99달러) | Android가 쓸 만해진 뒤 결정. 설계는 §12대로 미리 맞춤 | 지금 쓸 Mac이 없으면 비용만 |
| **D7** | Todo·Clock·Calc 동기화 | `appDataFolder`에 종류별 항목, **항목 단위 병합**(파일 단위 충돌 사본 아님)을 MEMO-SYNC 엔진 옆에 새로 설계 | JSON 한 파일은 파일 해시 충돌로는 쓸모없는 사본만 생긴다 |
| D8 | 동기화가 꺼진 사용자의 유실 방지 | 첫 실행 안내 + 쌓이면 한 번 권함 + 앱 밖으로 내보내기 | 앱 삭제 = 데이터 삭제 |
| D9 | 아이콘 | 남은 틴트 grey 바탕에 다섯 틴트 점 | 다른 앱 색과 안 겹침 |
| D10 | 렌더러 | 0단계 ⑥에서 FemtoVG vs Skia를 재고 작은 쪽 | 크기 원칙 |
| D11 | 배경화면 비침 | **기본 끔**, 설정에서 켬 | 합성 비용·깜빡임·가독성 위험 |
| D12 | 자동화 권한 | 공유·`PROCESS_TEXT`는 늘 열림, 그 밖은 "자동화 허용"(기본 끔) + 자동화 열쇠, 읽기는 `ContentProvider`, 지우기 없음 | 에이전트 친화와 남의 앱의 오용 사이 |
| **D13** | 쓸 기기와 Android 판 | 기기를 알려 주시면 minSdk를 그 판 근처로 올림(예: 31+) | API 26–30을 빼면 백업 규칙·위젯·권한 분기가 크게 준다 |
| **D14** | 서명 키와 패키지 이름 | 릴리스 키 하나를 처음부터 만들고 **백업 위치만 기록**(값 아님). 패키지 이름은 기현님이 가진 도메인으로(예: `io.github.from104.glasslet`) | 키를 잃거나 패키지를 바꾸면 재설치 = 로컬 삭제. 키 SHA-1이 OAuth 클라이언트를 정한다 |
| D15 | Day 모바일 1차 범위, 로그인 묶기 | 1차는 구글 캘린더만, CalDAV는 2차. 구글 로그인은 한 화면에서 Memo(`drive.appdata`)·Day(`calendar`) 범위를 차례로 받음 | 같은 계정을 두 번 고르게 하지 않음. CalDAV 앱 비밀번호 입력은 휴대폰에서 부담 |
| D16 | Memo 편집 방식 | 보기/원본 편집 분리 | 터치에서 렌더된 글 인라인 편집은 어렵고 위험 |
| D17 | 같은 알람이 PC와 휴대폰에서 둘 다 울리나 | 알람마다 "울릴 곳"(이 기기/모든 기기), 기본은 만든 기기 | 둘 다 울리면 시끄럽고, 하나만 울리면 놓친다 |
| D18 | 알람 정책(소리·진동·방해 금지) | 시스템 알람 소리와 알람 스트림(방해 금지의 "알람 허용"을 따름), 앱 자체 소리는 2차 | 시스템 설정을 따르는 것이 접근성 원칙과 맞음 |
| D19 | Todo·Day·Clock 데이터만 폰에 있는 2~4단계 동안 | Memo 동기화를 2단계로 당김 + 매일 자동 내보내기(앱 밖 폴더, SAF로 한 번 고름) | 단계 사이에 잃지 않게 |
| D20 | FFI | 수동 JNI + JSON | 의존성 0, 함수 수가 적음. Compose로 가면 다시 봄 |

---

## 15. MEMO-SYNC 스레드에 넘길 것

1. `glasslet-google`의 TLS를 기능으로 나누기(`tls-native`/`tls-rustls`).
2. `AccessTokenProvider` 트레이트(갱신 토큰 보유를 클라이언트 밖으로).
3. "복원 뒤 첫 동기화" 규칙(§7.3).
4. Worker에서 안전 장치에 걸렸을 때 회차를 멈추고 확인을 앱에 넘기는 상태 값.
5. `DirLock` 30초 강제 해제 문제(§3 ④) — 데스크톱 동기화에도 해당.

---

## 16. 검토 기록

- 판 1(`bee15f5`) → Fable(Claude CLI, `--model fable`)과 `agy -p`가 따로 읽고 지적, 판 2에서 반영. 두 검토의 치명 지적은 겹쳤다.
- 반영한 치명 지적: ① 동시 쓰기(clock·reminders가 다시 읽지 않고 덮음, 소스 확인) ② 백업 복원으로 옛 상태 부활(`dataExtractionRules` API 31+ 전용, 본문 복원 시 쌍둥이·되살아남) ③ 알람 사슬(Direct Boot, 패키지 교체, 미리 N개 예약, 소리는 포그라운드 서비스) ④ `USE_FULL_SCREEN_INTENT`, API 31–32 `SCHEDULE_EXACT_ALARM` ⑤ jiff `tzdb-concatenated` 없음(소스 확인) ⑥ `.so` 둘로 나눔 → 하나로 ⑦ 알람 화면을 Slint Activity로 → Kotlin ⑧ 환경 변수 경로 → `is_scratch` 부작용·`set_var` 위험(소스 확인) → `paths::init` ⑨ `DirLock` 30초 강제 해제(소스 확인) ⑩ 맞춤 URI 대안 (a) 불가(구글 2023 제한) → 삭제 ⑪ D2가 문 역할을 못 함 → 기한과 Compose 대안 ⑫ `look`이 `window`에 잠김·앱 하나 가정(소스 확인) ⑬ `glasslet-google`·`memo-sync`가 이미 커밋돼 리팩터 대상.
- 반영한 중요 지적: §2.1 "확인" 표기 하향, TLS가 하드코딩, onPause 저장과 IME 확정, fsync, 예측형 뒤로 1차로, 글자 배율 토큰, 위젯 낡음·색 출처, 자동화 권한 모순 정리, D7 항목 단위 병합, iOS 미리 예약 모양, 빠진 결정 D13~D20.
- 받아들이지 않은 것: "`write_atomic`에 fsync 없음"(agy) — 소스는 파일을 `sync_all`한다. 폴더 sync만 빠져 그것만 넣었다. "android-activity 다중 Activity"는 근거가 없어 미확인으로 두고 Kotlin 화면으로 피했다.
- 판 3: 검토자가 말한 사실을 직접 다시 봤다. 소스(clock·reminders 저장, `look` 정적 상태, TLS 하드코딩, 클라이언트의 갱신 토큰, 동기화 잠금 범위)와 웹(1.19.0 문서, `Key.Back`, 구글 맞춤 스킴 제한, AOSP 전체 화면 인텐트, Auto Backup). 그 결과 사이드로드 전체 화면 인텐트는 "기본 켜짐"으로, 백업 규칙은 정적이라 런타임 선택은 `BackupAgent`로, 자동화의 맞춤 권한은 Tasker·adb를 막으므로 "자동화 열쇠"로 바꿨다. §0.1(정해진 방향에서 달라진 것)을 더했다.
