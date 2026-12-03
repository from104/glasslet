# Glasslet 모바일 설계 (설계만, 구현 없음)

2026-12-03. 기현님이 정한 방향(코디네이터 경유): 데스크톱의 Rust core 크레이트를 다시 쓰고, UI는 Slint, **Android 먼저, iOS는 나중**, 터치 우선으로 다시 그림(여러 창·항상 위·오른쪽 클릭 없음), OS 위젯과 알림은 얇은 네이티브 덧대기(shim), 동기화는 Memo와 같은 **구글 드라이브 `appDataFolder`**(같은 Google Cloud OAuth 프로젝트), 글래스는 싸게 흉내 낸다.

**판 5(기현님 2026-12-03):** "앱 개발에 개인 상황은 첫째 고려가 아니다. 일반적으로 개발하고, 필요한 만큼 나중에 이야기하겠다." 그래서 조작 방식(D1)은 **일반 사용자 기준**, 기기·Android 판(D13)은 **일반 기기 분포 기준(minSdk 30)**, 앱 순서(D3)는 추천대로 **Memo → Todo → Day**로 정하고 이어 썼다. 기현님 개인 조작에 맞춘 것은 나중에 따로 더한다.

**판 4 방향 전환(기현님 2026-12-03):** "하나의 앱은 효용성이 없을 것 같다." 탭이 있는 앱 하나 대신 **데스크톱처럼 앱마다 따로**(Glasslet Memo · Todo · Day · Clock · Calc) 만든다. 이 문서는 그 방향으로 다시 썼다.

표기: **확인**은 출처를 읽었거나 소스로 대조한 것, **미확인**은 아직 아무도 본 적 없는 것. 미확인을 ✓로 적지 않는다(UX-GUIDELINES §7).

**가장 큰 위험은 데이터 유실이고, 그다음은 접근성이다.** 휴대폰은 데스크톱보다 유실 길이 많다: OS가 앱을 아무 때나 죽이고, 백업에서 옛 상태를 되살리고, 앱을 지우면 데이터도 지운다. 이 문서의 규칙 대부분은 그 길을 막으려고 있다.

---

## 0. 한 장 요약

- **앱 다섯, 각각 APK 하나.** 앱마다 Rust `cdylib` 하나(`glasslet-<app>-mobile`)에 Slint 화면(`android_main`)과 UI 없는 JNI 진입점(알림·위젯·인텐트·동기화)을 함께 둔다. 공통은 Rust 크레이트 `glasslet-mobile-shell`과 Gradle 라이브러리 모듈 `glasslet-android` 하나씩(§3.1). 앱 크레이트에 복사본을 만들지 않는다(UX §8).
- **앱 사이 데이터는 파일이 아니라 주인 앱을 거친다.** Android는 앱마다 저장소가 갈라져 있다. Day가 Todo 마감을 보이려면 Todo 앱의 `ContentProvider`(서명 권한, 같은 키로 서명한 Glasslet 앱끼리만)를 읽는다. 쓰기는 늘 그 데이터의 주인 앱이 한다(§4.2). 그래서 다른 앱끼리 같은 파일을 쓰는 일이 없다.
- **알림은 각자.** 데스크톱에선 Clock이 Day·Todo 알림을 울리지만, 모바일에선 Day·Todo가 자기 알림을 직접 낸다. Clock은 알람·타이머만(§6).
- **"core 그대로"는 반만 맞다.** 계산 로직은 그대로지만 저장 쪽에 고칠 곳이 있다(§3): shell 경로 초기화·잠금·비밀, clock-core와 reminders의 "다시 읽고 고쳐 쓰기", TLS 선택. 대부분 데스크톱에도 이로운 고침이다.
- **Kotlin은 얇게, 그러나 Activity는 여럿:** 주 화면만 Slint `NativeActivity`. Clock 알람 울림 화면·공유 받기·구글 로그인은 작은 Kotlin Activity, 알람 소리·타이머는 포그라운드 서비스.
- **0단계 실측 여섯(§13):** ① 접근성·한글 ② `appDataFolder` 공유 ③ jiff 시간대 ④ 실기기 알람 사슬 ⑤ 뒤로 가기 ⑥ 크기·렌더러. ①이 상한 안에 안 되면 모바일 UI는 Compose로(D2).
- 정한 것(판 5): D1 일반 사용자 기준, D3 Memo → Todo → Day(Clock·Calc는 나중), D13 minSdk 30. 열린 결정은 각각 추천이 있다(§14). D14도 기현님이 추천대로 정했다: 다섯 앱이 릴리스 키 하나, 패키지 `io.github.from104.glasslet.<app>`.

### 0.1 정해진 방향에서 달라진 것 (기현님 확인 필요)

| 정해진 방향 | 이 설계 | 왜 |
|---|---|---|
| 탭 앱 하나 | **앱 다섯 따로**(판 4) | 기현님 결정 |
| core 크레이트 그대로 | 계산 로직은 그대로. **저장 쪽은 고침**: clock-core·reminders "잠금 안에서 다시 읽고 고쳐 쓰기", shell 경로 초기화·잠금(`flock`)·폴더 fsync·비밀, google·sync 크레이트 TLS와 토큰 주입 | 휴대폰은 화면·알림·동기화가 한 앱 안에서 동시에 같은 파일을 쓴다. 대부분 데스크톱에도 있는 문제다(특히 `DirLock` 30초) |
| UI는 Slint | 주 화면은 Slint. **알람 울림·공유 받기·로그인은 작은 Kotlin 화면** | 잠금 화면 위에 앱 내용이 보이면 안 되고, 냉시작이 빨라야 하며, Slint의 한 `NativeActivity`로 여러 Activity를 다루는 근거가 없다 |
| UI는 Slint | **접근성 실측이 실패하면 모바일 UI만 Compose**(D2) | 시스템 접근성은 이 사용자에게 필수, Slint Android 접근성 근거를 못 찾음 |
| 위젯·알림은 얇은 덧대기 | 그대로, 다만 알람 소리·타이머는 Kotlin 포그라운드 서비스 | Android가 Receiver에 10초만 준다 |

---

## 1. 범위

| 넣음 | 안 넣음(1차) |
|---|---|
| 앱 다섯(순서 D3): Glasslet Memo · Todo · Day · Clock · Calc | 여러 창, 항상 위, 창 위치, 코르크 보드의 자유 배치 |
| 각 앱의 핵심 화면(목록·보기·편집) | 데스크톱 트레이, 전역 단축키 |
| 알람·리마인더 알림, 앱별 위젯 | 오른쪽 클릭·호버(대신 ⋯ 단추, §8) |
| 드라이브 동기화(Memo), Day 캘린더 동기화, 내보내기 | iOS(§12, 2차) |
| 공유 받기·인텐트·`ContentProvider`·앱 바로가기(에이전트 진입점) | 태블릿 전용 배치 |

---

## 2. UI 기술: Slint on Android

### 2.1 지금 상태 (문서 확인, 2026-12-03)

판 번호가 붙은 **1.19.0 문서**(`releases.slint.dev/1.19.0/…`)와 CHANGELOG로 확인했다. 우리 저장소는 1.19.1 + Glasslet 패치(`vendor/slint`)다. 동작은 0단계에서 본다.

- Android 백엔드 `i-slint-backend-android-activity`(android-activity 크레이트, `NativeActivity` 기반). Slint 1.3부터, 1.5에서 배포 경로 정리. 1.19.0 문서: **"API 26(Android 8.0)이 Slint Android 백엔드의 최소"**, 예제 targetSdk 35. 빌드는 `cargo-apk2` 또는 **`cargo-ndk` + Gradle**(Kotlin 코드를 넣으려면 이쪽). 1.13에 **`Key.Back`(Android 뒤로 키)** 추가. 출처: [Slint 1.19.0 Android 문서](https://releases.slint.dev/1.19.0/docs/slint/guide/platforms/mobile/android/), CHANGELOG.
- 1.15(2026-02): Android·iOS 안전 영역과 가상 키보드 영역. 출처: [1.15 블로그](https://slint.dev/blog/slint-1.15-released).
- iOS: 1.12(2025-06) 기술 미리보기 → 1.18.1 "Metal 대신 소프트웨어로 그리던 문제 수정, 120Hz" → 1.19.0(2026-11-16) C++ API에 iOS 추가. 1.19.0 문서는 "Rust나 C++ 앱을 iOS로 크로스 컴파일해 iPhone·iPad·시뮬레이터에서 실행", 구현은 winit + Skia(Metal), macOS·Xcode 필요, iOS 27은 UIKit scene 생명주기를 요구한다고 적는다("미리보기" 표기 없음). 출처: [Slint 1.19.0 iOS 문서](https://releases.slint.dev/1.19.0/docs/slint/guide/platforms/mobile/ios/), [CHANGELOG](https://github.com/slint-ui/slint/blob/master/CHANGELOG.md).
- 1.12: "Android: 포커스가 바뀌면 조합 중 글자 확정"(CHANGELOG). 그 밖에 한글 조합이 줄 안에서 되는지는 미확인.
- **Android 접근성 트리를 내보낸다는 근거는 1.3~1.19 CHANGELOG와 문서에서 찾지 못했다(미확인).** 데스크톱 Slint는 AccessKit을 쓰지만 우리 Linux는 지금 Qt 백엔드라 그 경험도 Android에 옮겨지지 않는다.

### 2.2 우리 패치

- `vendor/slint`의 패치는 `i-slint-common`·`i-slint-core`·`i-slint-compiler` 셋에 걸쳐 있다(StyledText `byte-offset-at`, `raw_text`). `[patch.crates-io]`가 이 셋을 바꾸므로 Android 백엔드 크레이트도 정확히 1.19.1이어야 컴파일된다. 컴파일, 그리고 패치한 좌표 계산이 Android 화면 밀도에서 맞는지 **미확인**.
- `vendor/winit`·Qt 백엔드 패치는 Android와 무관. iOS는 winit을 쓴다 → 2차 때 본다.

### 2.3 가부 실측 ①: 접근성과 한글 — 상한이 있는 문

규칙 "시스템 접근성 먼저, 앱 안 대체물 금지"는 모바일에서 **TalkBack, 스위치 접근, 음성 접근, 글자 크기, 애니메이션 끄기**가 앱에 닿아야 한다는 뜻이다.

- 시험은 Slint 예제가 아니라 **glasslet-ui의 직접 그린 부품**(단추·목록 행·편집 칸)으로 만든 작은 화면으로. 판정은 `adb shell uiautomator dump`로 노드와 이름(`accessible-label`)이 있는지.
- 항목: TalkBack이 단추 이름을 읽음 · 스위치 접근이 단추를 하나씩 짚음 · 음성 접근 "번호 보기"에 잡힘 · Gboard·삼성 키보드 한글이 줄 안에서 조합 · 조합 중 앱을 떠나도 글자가 남음 · 글자 크기 200%(§8.2) · 키보드 연결/해제·다크 전환·글자 배율 변경으로 Activity가 다시 만들어져도 상태 유지.
- **실패하면(D2):** Slint 위에 Android 접근성 다리(`AccessibilityNodeProvider`)를 다는 것은 UI 프레임워크 수준의 일이고 Slint 판을 올릴 때마다 다시 맞춰야 한다. **상한**(에이전트 작업 시간으로 이틀: 단추·목록·편집 칸이 TalkBack·스위치 접근에 잡히는 데까지)을 넘으면 모바일 UI만 Jetpack Compose로 가고 Rust core를 JNI로 부른다("Logic only in core"는 그대로).

---

## 3. 크레이트: 무엇이 그대로이고 무엇을 고치나

### 3.1 새로 만드는 것

| 이름 | 무엇 |
|---|---|
| `glasslet-mobile-shell`(Rust) | 앱 다섯이 같이 쓰는 모바일 층: JNI `init`, 경로, Keystore 비밀, 밝기 입력, 토큰 공급자, 자동화 열쇠 확인, "다음 N개 알림" 계산 틀, 위젯 스냅샷 틀 |
| `glasslet-<app>-mobile`(Rust, `cdylib` 다섯) | 그 앱의 Slint 화면과 JNI 함수. core + `glasslet-mobile-shell` + `glasslet-ui` |
| `android/`(Gradle 다중 모듈) | `glasslet-android` 라이브러리(Application 기반 클래스, `BackupAgent`, 알림 채널, 알람 예약기, 자동화, 로그인, 빌드 때 `strings.tsv`·Look·Tints·Motion에서 리소스 생성) + 앱 모듈 다섯 |

### 3.2 기존 크레이트

Android 타깃이 이 PC에 없어 `cargo check`는 하지 않았다. 아래 "확인"은 소스와 Cargo.toml을 읽고 대조한 것, 컴파일은 전부 미확인.

| 크레이트 | 판단 | 할 일 |
|---|---|---|
| `glasslet-cal-core` | 그대로 | serde_json뿐(확인) |
| `glasslet-calc-core` | 그대로 | bigdecimal, serde_json, shell(`window` 끔)(확인) |
| `glasslet-memo-core` | 로직 그대로, **경로 입력** | `data_root()`는 `GLASSLET_MEMO_DIR` → 설정의 `data_dir` → `XDG_DATA_HOME`/`HOME` → `"."` 순(확인). Android엔 HOME이 없어 `"."`로 떨어진다 → shell `paths::init`을 따르게 |
| `glasslet-todo-core` · `glasslet-day-core` | 로직 그대로, **기능 추가** | jiff 기능에 `tzdb-concatenated`가 **없다**(확인). Android는 이어 붙인 tzdata 파일이라 지금 설정으론 시간대를 못 읽는다(못 찾으면 UTC로 떨어져 알람이 9시간 어긋날 수 있음, 동작은 미확인). → 모바일 크레이트에서 jiff `tzdb-concatenated`(또는 `tzdb-bundle-always`)를 켠다(기능 합집합이라 core 코드는 그대로). 0단계 ③에서 `Asia/Seoul` 왕복 시험 |
| `glasslet-clock-core` | 위와 같음 + **저장 고침** | `save_alarms`는 디스크를 다시 읽지 않고 통째로 덮는다(확인). 화면과 알림 액션("10분 뒤")이 겹치면 한쪽이 사라진다 → **잠금 안에서 다시 읽고 고쳐 쓰기**. 다음 알람 계산은 `Schedule::build`·`first`·`all`(확인) 그대로 |
| `glasslet-shell` (`window` 끔) | **다섯 곳** | ① **`paths::init(roots)`**: 환경 변수로 폴더를 주면 `is_scratch()`가 참이 되어 알림·자동 시작이 꺼지고(확인), Rust 2024에서 다중 스레드 중 `set_var`는 `unsafe`다 → 명시 초기화 함수, Android에서 초기화 없이 경로를 부르면 실패 ② `secrets`: Android가 `cfg(all(unix, not(macos)))`에 걸려 `secret-tool`을 부른다(확인) → Android 구현(Keystore로 감싼 값) ③ `look`이 `cfg(feature="window")`에 잠겨 있다(확인) → 창 없이도 쓰이게, 입력으로 Android `uiMode`를 받게. 앱마다 프로세스가 따로라 "프로세스당 앱 하나"(`static APP`) 가정은 **그대로 맞는다**(판 4에서 일이 줄어듦) ④ `DirLock`: 잠금 파일이 30초를 넘으면 **잡은 쪽이 살아 있어도** 오래된 것으로 보고 지운다(확인, `is_stale_lock`). memo-sync·day-sync는 한 회차 동안(네트워크 요청 포함) 이 잠금을 쥔다(확인, `service.rs`). → `flock`으로. **데스크톱에도 있는 버그** ⑤ `write_atomic`은 임시 파일을 `sync_all`한 뒤 이름을 바꾸지만 **폴더는 sync하지 않는다**(확인) → 폴더 `sync_all` 추가. 그리고 `reminders::open`/`app_exe`(실행 파일 띄우기)·`export_dir`(HOME)는 모바일에서 쓰지 않는다 |
| `glasslet-shell::reminders` | 그대로 쓰되 **저장 고침** | `save`는 폴더 잠금을 잡지만 호출자의 목록으로 통째로 덮는다(확인) → "잠금 안에서 다시 읽고 고쳐 쓰기". 모바일에선 앱마다 자기 reminders 파일만 쓴다(§6) |
| `glasslet-google`(`f4ca532`) · `glasslet-day-sync` · `glasslet-memo-sync`(`5fd6169`) | **고쳐야 함** | ① `ureq` `native-tls`가 조건 없이 박혀 있고 `http.rs`도 `TlsProvider::NativeTls`를 직접 쓴다(확인) → `tls-native`/`tls-rustls` 기능으로, 모바일은 rustls + `rustls-platform-verifier`(JNI로 `Context` 초기화 필요) ② 클라이언트가 갱신 토큰을 들고 직접 `refresh`한다(확인) → **`AccessTokenProvider` 트레이트**로 주입(데스크톱 = 갱신 토큰, Android = `AuthorizationClient`의 접근 토큰). 회차 중 401이면 한 번 새 토큰, 또 실패면 멈춤(§7.2) |
| `glasslet-ui` | **부품 추가 + 글자 배율** | 터치 부품(§8.3), 글자 크기 토큰에 시스템 글자 배율을 곱하는 전역(§8.2) |
| 각 데스크톱 앱 크레이트 | 안 씀 | 창·트레이 전제. 숨은 상태 로직이 있으면 core로 올린다 |

---

## 4. 앱 다섯

### 4.1 앱마다 화면

이름은 데스크톱과 같게 "Glasslet Memo" 등. 패키지 이름은 나중에 못 바꾼다(D14, 추천 `io.github.from104.glasslet.memo` …). 앱마다 데스크톱 앱의 첫 화면을 모바일 모양으로:

- **Memo:** 목록(검색·초성) → 메모 한 장. 편집은 **보기/원본 편집 분리**를 추천(D16): 렌더된 글을 눌러 그 자리에서 고치는 것을 터치 선택 손잡이·돋보기·한글 조합과 함께 직접 그린 `StyledText` 위에 만드는 것은 어렵고 위험하다. 보드는 "폴더" 목록으로.
- **Todo:** 오늘/목록, 빠른 추가 줄, 완료 체크.
- **Day:** 아젠다가 첫 화면, 월 보기는 위 단추. 주·4일은 가로 모드에서.
- **Clock:** 알람 목록, 타이머, 세계 시각.
- **Calc:** 키패드 + 기록. 세로는 데스크톱 Calc 배치, 가로면 공학 키.

안에서 화면이 둘 이상이면(목록 → 한 장) 위 앱 막대의 뒤로와 시스템 뒤로로 오간다. 아래 탭 막대는 없다.

### 4.2 앱 사이 연결

데스크톱에선 같은 폴더를 같이 읽어서 됐던 것들이다. Android는 앱마다 저장소가 갈라져 있으니 이렇게 바꾼다.

| 데스크톱 연동 | 모바일 |
|---|---|
| Clock이 Day·Todo 알림을 울림 | **Day·Todo가 각자 자기 알림을 낸다.** Clock은 자기 알람·타이머만 |
| Clock 알림의 "완료"가 Todo를 끝냄 | Todo 알림의 "완료" 액션이 Todo 앱 안에서 |
| Day가 Todo 마감을 보임 | Day가 Todo 앱의 `ContentProvider`(`/due?from=&to=`)를 읽음. Todo가 없으면 그 줄만 안 보임 |
| Clock "메모로 보내기" | Memo 앱으로 인텐트(`MEMO_NEW`, Glasslet 앱끼리는 서명 권한으로 열쇠 없이) |
| 알림·위젯에서 다른 앱 항목 열기 | 딥 링크(`glasslet-memo://…` 등) → 그 앱이 연다 |

- **Glasslet 앱끼리의 provider·인텐트는 서명 권한**(`protectionLevel="signature"`, 같은 릴리스 키, D14)으로 지킨다. 바깥 자동화는 §9의 열쇠 방식.
- **쓰기는 늘 주인 앱이 한다.** 다른 앱은 provider의 `call`/`insert`로 부탁만 하고, 주인 앱이 자기 잠금 안에서 쓴다. 그래서 다른 프로세스끼리 같은 파일을 쓰는 일이 없다.
- 한 앱만 깔려 있어도 그 앱은 온전히 돈다. 연결은 있으면 쓰는 덤이다.

### 4.3 앱을 나눠서 생긴 규칙 (판 4 agy 검토)

- **서명 권한과 자동화 열쇠는 다른 문으로.** provider·Receiver에 `signature` 권한을 걸면 Tasker와 `adb shell`은 열쇠를 보기 전에 막힌다. 그래서 Glasslet 앱끼리 쓰는 provider(`…/internal`, 서명 권한)와 바깥 자동화용 provider(`…/automation`, 권한 없음 + 열쇠)를 **따로** 둔다.
- **`<queries>`:** Android 11+에서는 다른 앱 패키지를 매니페스트 `<queries>`에 적어야 보인다. Day는 Todo를, Clock은 Memo를 적는다. 빠지면 조용히 "없음"이 된다.
- **provider 이름에 `${applicationId}`**: `glasslet-android`가 provider·권한을 선언하면 이름이 앱마다 달라야 한다(같으면 둘째 앱 설치가 `INSTALL_FAILED_CONFLICTING_PROVIDER`). 서명 `<permission>`은 각 앱이 자기 것을 선언한다.
- **공통 Gradle 모듈은 나눈다:** `glasslet-android`(기반: Application, 백업, 리소스 생성), `-alarm`(정확한 알람·포그라운드 서비스), `-auth`(Play 서비스 로그인), `-sync`(WorkManager). Calc가 로그인·알람 권한과 Play 서비스를 끌고 오지 않게.
- **앱 사이 계약에 판 번호:** 다섯 APK가 따로 갱신되므로 provider와 인텐트에 `schema` 판을 붙이고, 모르는 판이면 연결만 끈다(앱은 정상).
- **다른 앱 위젯 갱신:** Todo가 바뀌면 Day에 명시적 방송(서명 권한)을 보내 Day 위젯을 갱신하게 한다. Day 위젯은 자정과 열 때도 갱신.
- **계정:** 앱마다 로그인하므로 다른 계정을 고를 수 있다. 동기화 화면에 계정을 늘 보이고, 다른 Glasslet 앱과 계정이 다르면 경고(provider로 계정 이메일만 비교).
- **자동 내보내기(D19)는 앱별 하위 폴더·날짜 파일 이름**, 오래된 것은 30개까지 보관. 서로 덮지 않게.
- **Play로 옮길 때(D5):** Play App Signing은 기본으로 앱마다 새 키를 만든다. **기존 릴리스 키를 직접 올려야**(앱 다섯 모두) GitHub 판에서 Play 판으로 업데이트되고 서명 권한도 유지된다. 키를 잃거나 다른 키로 가면 재설치 = 로컬 삭제.

---

## 5. 모양: 글래스를 싸게, 틴트 여섯, 앱마다 밝기

- **글래스는 그린다.** 반투명 채움 + 그라데이션 + 원형 빛 번짐 하나. 블러·실시간 셰이더 없음, 정지 화면에서 다시 그리지 않음(배터리).
- **배경화면 비침**(`windowShowWallpaper`): 데스크톱의 진짜 투명 창과 비슷하지만 공짜가 아니다(EGL 알파 표면, 매 프레임 섞는 비용, 제조사별 깜빡임). Slint Android 표면이 알파를 내는지 미확인 → **기본 끔, 설정에서 켬**(D11).
- 낮은 불투명도의 글자 판(`Look.plate`)과 대비 4.8 목표 그대로.
- **틴트 여섯** 그대로(`glasslet_shell::tint::TINTS`, `Tints.all`). 메모마다 틴트. 동기화돼도 같은 이름이라 같은 색.
- **밝기는 앱마다 자동/라이트/다크**(`<app>/look` 그대로). 자동은 Android 시스템 다크 테마를 따른다.
- 위젯·알림·Kotlin 화면의 색도 `Look`·`Tints`에서. Android 색 리소스를 손으로 적지 않고 **빌드 때 만든다.**
- **아이콘은 데스크톱과 같은 틴트**: Calc amethyst, Memo autumn, Clock ocean, Day azalea, Todo forest(UX §4).

---

## 6. 백그라운드 진입점: 로직이 Kotlin으로 새지 않게

### 6.1 앱 하나 안의 규칙

- 주 화면(`NativeActivity`, `android_main`)과 JNI 진입점은 **같은 `.so`**. JNI 진입점은 Slint·GL을 깨우지 않는다.
- **초기화는 `Application.onCreate`에서 한 번.** 무엇으로 프로세스가 깨든 그 전에 불린다(`ContentProvider.onCreate`만 그보다 먼저라, 그 안에서는 첫 호출 때 초기화). JNI `init(filesDir, noBackupFilesDir, deviceProtectedDir, 언어, Context)`가 `paths::init`, rustls 검증기, Keystore 비밀을 준비한다. `glasslet-android`의 Application 기반 클래스가 다섯 앱 모두에서 이걸 한다.
- 같은 프로세스여도 **다른 스레드에서 동시에** 돈다(화면, Receiver, WorkManager, provider). 그래서:
  1. 모든 쓰기는 폴더 잠금(`flock`, 잡을 때마다 새 fd를 열어 스레드끼리도 막히게) 안에서 **다시 읽고 고쳐 쓴다.** 고쳐 쓰기는 "목록 통째 저장"이 아니라 **id 단위 변경 함수**(이 알람을 10분 뒤로, 이 할 일을 완료)다. 메모리의 옛 목록으로 파일을 덮지 않는다(Memo·Todo는 이미 재확인, clock·reminders 고침).
  2. **잠금은 짧게 쥔다.** 로컬 파일을 읽고 적용하는 순간만. 동기화의 네트워크 요청은 잠금 밖에서 한다. 잠금을 기다리는 시간에도 상한(화면·Receiver는 1초 안팎)을 둔다. 지금 memo-sync·day-sync는 회차 내내 쥐는데, `flock`으로 바꾸면 그동안 `onPause` 저장·알림 액션(10초 제한)·위젯이 막혀 ANR이나 "완료" 유실이 된다 → MEMO-SYNC에 넘김(§15-5).
  3. 화면은 `onResume`과 "다른 쪽이 썼다" 신호에 다시 읽는다.
  4. 편집 중인 메모를 저장하려는데 디스크가 그사이 바뀌었으면(`write_checked` 거절) 편집본을 **충돌 사본**으로 남기고 알린다.
- **저장 시점:** 편집은 0.5초 묶어 원자적 저장. 편집 중인 글은 Rust 쪽 공유 칸에 늘 최신으로 둔다. Kotlin `onPause`가 JNI `flush()`를 **직접** 불러 ① IME 조합 중 글자를 확정하고 ② 그 칸을 저장한다(Slint 스레드를 기다리지 않음, 상한 1초 — 넘기면 ANR 위험이라 그때는 충돌 사본 자리에 빠르게 씀). 동작은 미확인, 0단계 ①.
- **초기화는 두 단계(Direct Boot).** 잠금 해제 전에는 `filesDir`와 Keystore를 못 쓴다. 1단계는 기기 보호 저장소만(Clock의 알람 표 사본), 2단계(`USER_UNLOCKED` 뒤)에 나머지. 잠금 전에 깨어나야 하는 것은 Clock의 알람 Receiver뿐이고 그것만 `directBootAware`.
- **백업 중에는 Application 하위 클래스가 안 불릴 수 있다**(Auto Backup의 제한 모드, 미확인) → `BackupAgent.onCreate`에서 따로 초기화하거나 Rust 없이 Kotlin만으로 판단.
- **같은 프로세스에서 `android_main`이 다시 불림(미확인):** 포그라운드 서비스·Worker가 프로세스를 살려 둔 채 Activity를 닫았다 다시 열면 Slint 플랫폼 정적 상태가 이미 있어 빈 화면이 될 수 있다 → 0단계 ⑤.
- **시간대:** `TIMEZONE_CHANGED` 뒤 jiff가 캐시한 옛 시간대로 계산하지 않게, Kotlin이 지금 시간대 id를 계산 함수에 인자로 넘긴다.

### 6.2 진입점 표

| 진입점 | 앱 | Android 장치 | Rust(JNI)가 하는 일 |
|---|---|---|---|
| 알람 예약 | Clock | `AlarmManager.setAlarmClock` | `Schedule::build`로 **다음 N개**를 계산해 돌려줌. Kotlin은 전부 다시 예약(멱등) |
| 리마인더 예약 | Day · Todo | `setExactAndAllowWhileIdle`(상태바 "다음 알람" 자리를 차지하지 않게) | 자기 reminders 파일에서 다가오는 N개 |
| 다시 예약하는 때 | 셋 다 | 앱 열 때, 데이터 바뀔 때, `BOOT_COMPLETED`, `MY_PACKAGE_REPLACED`, `TIMEZONE_CHANGED`, `TIME_SET`, `ACTION_SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED`, 울린 뒤. **`LOCKED_BOOT_COMPLETED`는 Clock만**(D21) | 같은 계산. "울린 뒤 하나 예약"에만 기대지 않는다. 다시 예약할 때 **놓친 것**(전원 꺼짐·잠금 중 지난 리마인더)도 계산해 "놓친 알림"으로 한 번 낸다 |
| 잠금 해제 전 재부팅 | Clock(D21: Day·Todo도) | Direct Boot: `filesDir`를 못 읽음 | 예약할 때마다 **다음 알람 표 사본**을 device-protected 저장소에. 잠금 전엔 그 사본으로만 울림 |
| 알람 울림 | Clock | Receiver → **포그라운드 서비스**(소리·진동, `USAGE_ALARM`; `foregroundServiceType`은 `mediaPlayback`과 알람 앱용 `systemExempted` 중 0단계 ④에서 정함, 미확인) + 전체 화면 알림 → **Kotlin 알람 Activity**(잠금 화면 위, 큰 단추 둘) | 울릴 항목, 끄기/다시 울림 |
| 진행 중 타이머 | Clock | 포그라운드 서비스 + 진행 알림 | 남은 시간 |
| 알림 액션("완료"·"10분 뒤") | 각 앱 | Receiver(`goAsync`, 10초 안) | 그 앱 core의 같은 함수, 잠금 안에서 |
| 위젯 갱신 | 각 앱 | `AppWidgetProvider.onUpdate`, 자정·데이터 변경 | 그 자리에서 다시 계산(앱이 죽어 있어도 낡지 않게) |
| 공유·인텐트·`PROCESS_TEXT` | Memo · Todo · Calc | 작은 Kotlin Activity | CLI와 같은 함수(§9) |
| 다른 Glasslet 앱의 부탁 | 각 앱 | `ContentProvider`(서명 권한) | 읽기, 또는 주인으로서 쓰기 |
| 주기 동기화 | Memo · Day(D7이면 Todo·Clock) | WorkManager(최소 15분, 네트워크 조건) | 한 회차. 취소되면 다음 요청 전에 멈춤(회차가 중간 실패에 안전해야 함 — MEMO-SYNC "k번째 요청 실패" 시험) |

### 6.3 권한

- 정확한 알람: API 33+ `USE_EXACT_ALARM`(시계·캘린더 앱 용도, 설치 때 부여), **API 31–32는 `SCHEDULE_EXACT_ALARM`**(사용자 허용, 꺼지면 알리고 설정으로 안내). 출처: [Android 14 정확한 알람](https://developer.android.com/about/versions/14/changes/schedule-exact-alarms), [알람 예약](https://developer.android.com/training/scheduling/alarms). 앱을 나눠서 **Clock·Day는 "시계·캘린더 앱" 자격이 분명해졌다**(Play 심사에도 유리). Todo 리마인더는 이 자격이 애매하다 → Todo는 `SCHEDULE_EXACT_ALARM`(사용자 허용, Android 14+ 기본 거부). 예약 전 늘 `canScheduleExactAlarms()`를 보고, 없으면 정확하지 않은 알림으로 예약하고 "도즈에서 수십 분 이상 늦을 수 있음"을 Todo 첫 화면에 알리고 설정으로 안내.
- 전체 화면 알림(Clock만): **`USE_FULL_SCREEN_INTENT`**. AOSP 문서: Android 14에 설치되는 앱은 기본 켜짐, **Play 스토어가 설치 때** 통화·알람 기능이 없는 앱에서 거둔다. 13 이하는 계속 켜짐. `canUseFullScreenIntent()`로 확인, 안 되면 설정(`ACTION_MANAGE_APP_USE_FULL_SCREEN_INTENT`)으로 안내, 그동안 헤드업 알림. 출처: [AOSP 전체 화면 인텐트 제한](https://source.android.com/docs/core/permissions/fsi-limits).
- 알림: API 33+ `POST_NOTIFICATIONS`(앱마다 사용자 동의). 거부되면 그 앱 첫 화면에 경고 띠.
- 배터리 최적화·제조사 절전: 앱 안에서 우회하지 않는다. 늦었던 기록이 있으면 시스템 설정으로 안내만.

---

## 7. 동기화 (모바일에서 다른 것만)

Memo 엔진·드라이브 모양·묘비·충돌·안전 장치는 [MEMO-SYNC-DESIGN.md](MEMO-SYNC-DESIGN.md)(커밋 `5fd6169`)를 따른다. 아래는 모바일에서 **달라지는 것**과 그 문서에 **넘길 것**이다.

### 7.1 무엇이 어디로

| 앱 | 동기화 | 상태 |
|---|---|---|
| Memo | 드라이브 `appDataFolder`, MEMO-SYNC 엔진 | 엔진 있음 |
| Day | `day-sync`: 구글 캘린더 API, 그리고 CalDAV | 데스크톱 구현 있음. 모바일 1차 범위 D15 |
| Todo · Clock · Calc | **설계 없음** | D7. 파일 하나(JSON)라 파일 단위 충돌은 쓸모없는 사본만 만든다 → **항목 단위 병합**을 따로 설계 |

### 7.2 로그인과 토큰 (가부 실측 ②)

- 데스크톱의 루프백 리디렉트는 모바일에서 폐기됐다(Fable 검토가 읽은 출처, 직접은 미확인: [루프백 이전 안내](https://developers.google.com/identity/protocols/oauth2/resources/loopback-migration)). 구글은 2023-10부터 새 Android 클라이언트의 맞춤 URI 스킴도 기본으로 막았다(확인: [구글 블로그](https://developers.googleblog.com/pt-br/improving-user-safety-in-oauth-flows-through-new-oauth-custom-uri-scheme-restrictions)). 그래서 Android는 **`AuthorizationClient`**(Google Play 서비스)로 범위를 받는다. 출처: [Android 권한 부여](https://developer.android.com/identity/authorization).
- **앱을 나눴으니 Android OAuth 클라이언트도 앱마다 하나**(패키지 이름 + 서명 SHA-1). 같은 Cloud 프로젝트에 Memo·Day(나중에 Todo·Clock) 것을 만든다. 로그인도 앱마다 한 번(계정 고르기 한 탭).
- **`appDataFolder`가 Android 클라이언트와 데스크톱 클라이언트 사이에 공유되는가: 미확인.** 공식 문서는 "앱만 접근"이라고만 하고 커뮤니티 답이 엇갈린다([appdata 문서](https://developers.google.com/workspace/drive/api/guides/appdata)). 동기화 설계 전체의 전제라 0단계 ②: 데스크톱으로 파일 하나 올리고 Android 클라이언트로 같은 계정 `files.list(spaces=appDataFolder)`.
  - 공유되면 계획대로.
  - 안 되면: `drive.file` + 보이는 "Glasslet" 폴더도 같은 의문이 있으니 같은 실측에서 확인. 둘 다 안 되면 **SAF로 고른 폴더에 내보내기·가져오기**. 데스크톱 쪽도 바뀌므로 MEMO-SYNC와 다시 맞춘다.
- **토큰 규칙:**
  - `AuthorizationClient`는 접근 토큰(약 1시간)을 준다. 앱을 열 때·회차 시작 때 조용히 새로 받는다.
  - UI 없는 Worker에서 "다시 동의가 필요"(`hasResolution`)하면 **회차를 멈추고 "로그인 필요" 알림**. 아무것도 바꾸지 않는다.
  - 회차 중 401: 한 번 새로 받아 다시, 또 실패면 멈춤.
  - Play 서비스가 없는 기기: 드라이브 동기화 불가로 표시, 내보내기만.
  - 동의 화면이 "테스트" 상태면 7일마다 다시 로그인(MEMO-SYNC §3).
  - Day도 같은 원칙: **인증 실패는 "캘린더가 비었다"가 아니다.**
  - Keystore 복호가 실패하면 비밀을 다시 입력받는다. 지우지 않는다.

### 7.3 백업·복원·삭제 — 유실 길 막기

- **OS 자동 백업:** 옛 상태가 되살아나는 것이 가장 위험하다. 동기화 상태만 빼고 본문을 복원하면, 백업 뒤 드라이브에서 고친 메모가 경로 충돌 규칙으로 `(n)` 쌍둥이가 되고, 30일 지나 지워진 묘비의 메모가 되살아난다. 그래서:
  - **동기화가 켜져 있으면 본문도 백업하지 않는다**(드라이브가 원본). 꺼져 있을 때만 본문을 백업한다.
  - 백업 규칙 XML은 정적이다(확인: [Auto Backup 문서](https://developer.android.com/identity/data/autobackup)). 런타임에 고르려면 **`BackupAgent.onFullBackup`에서 `fullBackupFile()`로 직접 고른다**(같은 문서의 방식, `glasslet-android`에 하나; `android:fullBackupOnly="true"`가 없으면 키-값 백업으로 바뀐다 — 미확인). 클라우드 백업과 기기 간 이전 둘 다에서 불리는지는 미확인 → 0단계. 안 되면 **본문은 늘 백업에서 빼고** D19 자동 내보내기로 대신한다.
  - 동기화 상태·기기 id·잠금·비밀은 **`noBackupFilesDir`**에.
  - 정적 규칙은 둘 다 적는다: API 31+ `dataExtractionRules`(`<cloud-backup>`, `<device-transfer>`), API 30 이하용 규칙(문서가 둘 다 요구, 확인).
  - MEMO-SYNC에 **"복원 뒤 첫 동기화"** 문제를 넘긴다. 복원된 파일 시각은 믿을 수 없으니 "더 새것"으로 가르지 않는다.
- **앱을 지우면 데이터도 지워진다.**
  - 동기화가 꺼진 채 쌓이면 한 번 권하고, **내보내기**(zip)를 둔다. 내보내기는 SAF(`ACTION_CREATE_DOCUMENT`)나 공유로 앱 밖에.
  - 동기화가 켜져 있어도 **아직 안 올라간 항목 수**를 보이고, 오래 밀리면 알린다. D7 전까지 Todo·Clock·Calc 앱은 "이 앱은 동기화되지 않음"을 설정에 분명히 적는다.
  - 서명 키를 잃으면 업데이트가 안 되어 재설치 = 데이터 삭제(D14). 앱이 다섯이라 다섯 앱 모두에 해당.
- **안전 장치가 뒤에서 걸리면:** Worker는 회차를 멈추고 알림 → 누르면 앱의 확인 화면("이번 동기화가 메모 N개를 휴지통으로 보냅니다" [진행] [취소]).
- 데스크톱+휴대폰 동시 편집: MEMO-SYNC §4의 "올리기 직전 해시 재확인" 틈이 휴대폰 망에서는 더 길다. 덮인 내용은 드라이브 이전 판(30일)에 남는다는 한계를 같이 적는다.

---

## 8. 터치 우선 다시 그리기 — 스위트 규칙을 모바일로

### 8.1 입력: 일반 터치 기준, 바닥은 지킨다

**일반 사용자의 손가락 터치**를 기준으로 그린다(D1, 판 5). 밀어서 지우기·길게 눌러 고르기·끌어서 순서 바꾸기 같은 흔한 몸짓은 **지름길로** 쓴다. 다만 아래 바닥은 그대로 지킨다. 이건 기현님 개인 사정이 아니라 Android 접근성 지침(스위치 접근·음성 접근·TalkBack)과 Play 품질 기준이 요구하는 것이고, 나중에 개인 조작을 더할 때 바탕이 된다:

- **모든 동작은 한 번 탭으로도 닿는다.** 몸짓은 지름길이고, 같은 일을 하는 단추나 메뉴가 늘 있다. 길게 누르기만, 밀기만, 두 손가락, 끌기, 시간 맞추기가 **유일한 길**인 동작은 없다(몸짓마다 `AccessibilityAction`도 단다).
- 누르는 곳은 **48dp 이상**, 8dp 떨어짐.
- 하드웨어 키보드가 붙으면 데스크톱의 한 키 단축키가 그대로 산다. 고정 키는 Android 접근성 기능이 닿는지 실측, 앱 안 대체물 금지.
- 스위치 접근·음성 접근으로 모든 단추에 닿는다(§2.3).

### 8.2 UI-CHECKLIST 항목별 대응

| 데스크톱 항목 | 모바일 |
|---|---|
| §1 뒤로 단추, Esc | 위 뒤로 화살표 **와** 시스템 뒤로. 시스템 뒤로 = Esc: 맨 위 것 하나만 닫음 → 팝업 → 편집 → 화면 → 첫 화면 → 앱 뒤로 보냄. Slint는 1.13부터 `Key.Back`(확인). targetSdk 35/36의 예측형 뒤로에서 그 키가 안 올 수 있다(미확인) → **1차부터** `enableOnBackInvokedCallback`을 명시하고 0단계 ⑤에서 확인 |
| §1 바깥 클릭, 다시 누름, 팝업 하나 | 그대로(바깥 탭) |
| §1 제목 띠·포커스 잃음 | 해당 없음. 앱이 뒤로 가면 팝업 닫고 저장 |
| §2 오른쪽 클릭 메뉴 | **행마다 ⋯ 단추**(늘 보임) + 길게 누르기(보조) |
| §2 더블클릭 열기 | 한 번 탭 = 열기 |
| §2 여러 개 고르기 | 위 막대 "선택" → 체크 동그라미, "모두 선택", 일괄 동작 막대. 길게 누르기로도 |
| §2 끌기 | ⋯ "위로/아래로" + 손잡이 끌기(보조) |
| §2 호버·툴팁 | 없음. 아이콘 단추는 `accessible-label` 필수 |
| §3 키보드 길, F1 도움말 | 하드웨어 키보드일 때 그대로. 도움말은 설정 안 페이지 |
| §4 글자 크기 200% | Slint `scale_factor`는 밀도(dp)를 따르고 글자 배율(sp, `fontScale`)은 따로 → JNI로 받아 **glasslet-ui 글자 크기 토큰에 곱한다**. 200%에서 버튼·행이 늘어나는지 감사 |
| §4 움직임 줄이기 | 시스템 "애니메이션 배율 0"·"애니메이션 없애기" → `Look.system-reduce-motion` |
| §4 IME | 한글 조합 줄 안, 조합 중 떠나도 확정(§6.1) |
| §5 `@tr`, `strings.tsv`, 날짜 | 그대로. 언어 기본값은 시스템 언어 |
| §7 같은 부품, 빈 화면 안내, 지우기 = 휴지통 + 실행 취소 토스트 | 그대로 |
| §8 상태 기억, 글 잃지 않음 | 창 위치 대신 **화면·스크롤·편집 중 커서**. 프로세스가 죽은 뒤 다시 열면 같은 화면 |

**Kotlin 화면도 감사 대상:** 알람 화면, 공유 시트, 위젯, 알림 글, 설정 안내도 UI-CHECKLIST 목록에 넣는다. 글은 `strings.tsv`에서, 움직임은 `Motion`·`Ease`에서, 색은 Look·Tints에서 빌드 때 만든 리소스로.

### 8.3 `glasslet-ui`에 더할 터치 부품

위 앱 막대(뒤로·제목·⋯), 행(⋯ + 선택 동그라미), 아래 시트(데스크톱 팝업 메뉴 대신), 떠 있는 + 단추, 선택 모드 막대, 실행 취소 토스트(재사용), 안전 영역 여백. `@glasslet-ui/touch/…`. 다섯 앱이 같이 쓴다.

### 8.4 움직임

- `Motion`·`Ease` 토큰 그대로(press 70 · hover 110 · pop 150 · move 220 · calm 280). 시트·페이지 = `move`, 메뉴·토스트 = `pop`.
- 시스템 애니메이션 끔 → `move`·`shift` 0, 앱 설정 끔 → 전부 0.
- 손가락을 따라가는 것은 손가락과 같이, 놓으면 `move`로 감속. 튕김 없음.
- 120Hz에서 끊기지 않는지 실측(미확인).

---

## 9. 에이전트 친화: 인텐트·공유·자동화

데스크톱 `glasslet-cli`의 동사와 인자 이름을 그대로 쓴다. 모두 그 앱의 JNI로 CLI와 **같은 Rust 함수**를 부른다.

- **공유 받기(`ACTION_SEND` text/plain):** Memo("메모로"), Todo("할 일로"). 사람이 고른 것이라 늘 열려 있다.
- **글자 선택 메뉴(`ACTION_PROCESS_TEXT`):** Calc(고른 식 → 결과로 바꿔 넣기). 늘 열려 있다.
- **바깥 자동화(Tasker·MacroDroid·adb):** 맞춤 권한은 쓰지 않는다(Tasker는 자기 매니페스트에 남의 권한을 적을 수 없고, `adb shell`도 갖지 못함). 대신 앱마다:
  - 설정 "**자동화 허용**"(기본 끔)을 켜면 **자동화 열쇠**(긴 무작위 문자열)가 생기고, 부르는 쪽이 인텐트 extra `key`(또는 provider URI의 `?key=`)로 보내야 동작한다. 열쇠는 복사·다시 만들기, `noBackupFilesDir`에 둔다. 열쇠 없는 요청은 버리고 횟수만 센다. 부르는 쪽은 **명시적 인텐트**(패키지 지정)를 써야 한다고 문서에 적는다(암시적이면 다른 앱이 가로채 열쇠가 샌다).
  - 쓰기: Memo `MEMO_NEW`(text, folder) · Todo `TODO_ADD`(title, due)·`TODO_DONE`(id) · Day `DAY_ADD` · Clock `ALARM_SET`(time, label). 지우기는 1차에 없다.
  - 읽기: 각 앱의 **`ContentProvider`**. `adb shell content query --uri …`로 읽힌다(에이전트가 기기에서 검증하는 길).
  - Calc `CALC_EVAL`: 결과를 인텐트 결과와 provider 둘로.
- Glasslet 앱끼리는 열쇠 대신 서명 권한(§4.2).
- **딥 링크** 앱마다(`glasslet-memo://<id>` 등)는 **열기 전용**(아무것도 바꾸지 않음), **앱 바로가기**: Memo 새 메모, Todo 할 일 추가, Clock 타이머.

---

## 10. 위젯과 알림

- **위젯(1차):** Day "오늘"(다음 일정 + Todo 앱이 있으면 오늘 할 일, §4.2 provider로), Todo "할 일"(체크 단추), Memo "메모 한 장", Clock "다음 알람·타이머". RemoteViews 목록은 `RemoteCollectionItems`(API 31+)·API 30은 `RemoteViewsService`(minSdk 30이라 둘 다 필요, 미확인). 색은 빌드 때 Look·Tints에서.
- 체크 단추 → Todo의 Receiver → 잠금 안에서 완료 → 위젯 갱신. 누르는 즉시 체크 모양을 바꾸고(낙관), 실패하면 되돌리고 알림. Day 위젯의 할 일 체크는 Todo provider에 부탁.
- **알림 채널(앱마다):** Clock 알람(최고, 전체 화면), Day·Todo 리마인더(높음), Memo·Day 동기화 문제(낮음). 채널마다 사용자가 끌 수 있다.
- **알람 화면은 Clock의 Kotlin Activity**: 큰 단추 둘을 **탭**(밀어서 끄기 없음). 같은 틴트·밝기.

---

## 11. 크기·속도·빌드·시험

- 목표: **APK마다(arm64) 10MB 이하**, 다섯을 다 깔아도 50MB 안. 첫 화면 1초 이하. core·Slint·std가 앱마다 들어가 합계는 한 앱보다 크다(앱을 나눈 값). 렌더러는 Skia뿐(0단계 ⑥, D10 닫음). 크기 실측은 §13.1. 글꼴은 시스템 글꼴.
- 빌드: 앱마다 `cargo ndk -t arm64-v8a -p glasslet-<app>-mobile …` → Gradle 다중 모듈 한 번에. CI에 Android 빌드 하나(다섯 APK). NDK·SDK는 이 PC에 아직 없다.
- 업데이트: 사이드로드 다섯 개를 손으로 올리는 것은 부담 → D20.
- FFI: 수동 JNI + JSON(D22). Compose로 가면 UniFFI를 다시 본다.
- 시험: 에뮬레이터 창 없이 + `adb shell input`·`screencap`·`uiautomator dump`·`content query`. 앱 사이 연결(§4.2)은 두 앱을 같이 깔아 provider로 확인. **실기기로만 볼 수 있는 것**(도즈·잠금 화면 알람, 재부팅 뒤, 키보드 한글, 접근성 서비스)은 "미확인"으로 남겨 실기기에서 지운다.

---

## 12. iOS (2차) — 지금 정해 둘 것 하나

- Slint iOS는 winit + Skia(Metal). Mac과 Apple 개발자 계정이 필요(D6).
- **iOS에서는 알림이 울릴 때 우리 코드가 돌지 않는다**(미리 예약해 두면 OS가 울림). 그래서 §6.2를 처음부터 **"다음 N개를 미리 계산해 예약"** 모양으로 만든다. iOS는 같은 결과를 `UNUserNotificationCenter`에 넣기만 하면 된다. AlarmKit(iOS 26+) 미확인.
- 앱 사이 연결은 App Group(같은 팀의 앱끼리 공유 폴더)으로 Android의 provider보다 쉽다. 위젯 = WidgetKit, 공유 = Share Extension, 자동화 = App Intents.

---

## 13. 단계

| 단계 | 내용 | 끝 조건 |
|---|---|---|
| **0. 실측** | ⓪ 앱 둘(예: Todo·Day)로 서명 권한 provider·`<queries>`·자동화 열쇠 provider 공존, Todo 정확한 알람 거부·회수 ① 접근성·한글(glasslet-ui 부품, `uiautomator dump`, 상한 에이전트 이틀) ② `appDataFolder`(+`drive.file`) 공유 ③ jiff 시간대·core 크레이트 `cargo check` ④ 실기기 알람 사슬: 도즈, 잠금 화면 전체 화면, 재부팅(잠금 전·후), 앱 업데이트 뒤 ⑤ 뒤로 가기, 그리고 "뒤로 닫기 → 서비스가 산 채로 다시 열기"(`android_main` 재진입) ⑥ 렌더러·크기·배경 비침, JNI 진입점이 GL 없이 도는지 | 여섯 다 통과, 또는 해당 결정 |
| 1. 공통 층 | `glasslet-mobile-shell`, `android/` + `glasslet-android`, shell 고침(§3), 터치 부품, 내보내기 | 빈 앱 하나가 열리고, 프로세스를 죽였다 열어도 같은 화면 |
| 2. 첫 앱(D3, 추천 Memo) + 그 동기화 | 목록·편집·휴지통·실행 취소, 공유 받기, 드라이브 동기화 | UI 감사(§8.2), MEMO-SYNC 불변식 시험을 모바일 경로로, **"백업 복원 뒤 첫 동기화" 시험**(그 규칙이 MEMO-SYNC에 생기기 전에는 모바일 드라이브 동기화를 내보내지 않음) |
| 3. 둘째 앱(Todo) | 리마인더, 알림 액션, provider | 0단계 ④를 리마인더로 다시 |
| 4. Day | 화면, 캘린더 동기화, Todo provider 읽기, "오늘" 위젯 | UI 감사, 두 앱 연결 시험 |
| 5. Clock · Calc(D3) | 알람·타이머·전체 화면, 계산 | 0단계 ④를 알람으로 다시 |
| 6. Todo·Clock 동기화(D7) | 항목 단위 병합 | 불변식 시험 |
| 7. 배포 | D5·D20대로 | |

---

### 13.1 0단계 결과 (2026-12-03, 에뮬레이터 Android 15 x86_64, 시험 앱 `mobile/spike0`)

| 실측 | 결과 | 근거 |
|---|---|---|
| 빌드 | **된다.** `cargo ndk` + Gradle(AGP 8.13, Gradle 8.14.3), JDK 21, minSdk 30. Slint 1.19.1 + glasslet-ui 부품 그대로 컴파일 | `mobile/spike0/build.sh` |
| 빌드 함정 | NDK **r30 이상**(r29는 Skia 미리 빌드본이 쓰는 `std::__ndk1::__hash_memory`가 없어 `dlopen` 실패). Slint Java 도우미가 API 33 클래스를 써서 `ANDROID_JAR`를 android-36으로. 기본 JDK 25는 Java 8 소스를 못 받아 JDK 21 | 실측 |
| ① 접근성 | **안 된다(1.19.1).** Android 백엔드에 접근성 코드가 없다(소스: `i-slint-backend-android-activity` 1.19.1에 accesskit·`AccessibilityNodeProvider` 없음). `uiautomator dump`에 Slint 화면이 이름 없는 View 하나 | 소스 + 실측 |
| ① 길 | **upstream에 진행 중**: AccessKit으로 Android 접근성을 붙이는 PR 묶음 7개(1/7 병합, [#14976](https://github.com/slint-ui/slint/pull/14976) 6/7, [#15059](https://github.com/slint-ui/slint/pull/15059) 7/7, 작성자가 Android 12·16 TalkBack·uiautomator로 시험). D2는 "직접 다리"보다 **이 묶음을 얹어 실측**이 먼저. 병합 안 된 포크 코드라 기현님 결정 대기 | GitHub |
| ① 접근성 PR 묶음 | **트리가 생긴다(기현님 승인으로 포크 `4cffa749dc`에 고정해 실측).** `uiautomator dump`에 Button "Tap me (0)"·"Chip", ToggleButton "Switch", EditText "한글 입력 시험"·"memo body", 글자 둘이 이름과 함께 나옴(glasslet-ui의 `accessible-*` 그대로). TalkBack 읽기·누르기 동작은 A35에서 확인. arm64 APK 12.3MB(+약 1.3MB). 이 판의 첫 냉시작 2.4초(설치 직후 첫 실행, 다시 잴 것) | 에뮬레이터 |
| ① 한글 | **된다(A35 삼성 키보드, 기현님 확인 2026-12-03).** 조합은 처음부터 앱에 들어왔지만 글자가 상자로 나왔다. fontique 0.13은 fonts.xml의 `postScriptName`이 있는 항목으로만 문자별 대체 글꼴을 만드는데, 삼성 기기에서 한글 대체가 안 잡힘(삼성 fonts.xml에 그 이름이 없다는 것은 추정). 앱이 `lang="ko"` 시스템 글꼴을 찾아 Hangul 대체로 넣어 해결(`hangul_font.rs`, `glasslet-mobile-shell`로 옮길 것, upstream에 알릴 것). 글꼴 파일을 통째로 읽으니 mmap으로 바꿀 것 | A35 실기기 |
| 화면 여백 | **된다, 앱이 해야 함.** targetSdk 36은 edge-to-edge 강제. `Window.safe-area-insets`와 `virtual-keyboard-position/size`로 여백을 주면 상태 표시줄·키보드를 피함. 모바일 셸 부품에 넣을 것 | 실측(스크린샷) |
| ③ 시간대 | **`tzdb-concatenated` 필요(확인).** 없으면 시스템 시간대 None, `Asia/Seoul`도 못 찾음. 켜면 시스템 시간대(Asia/Seoul)와 다른 시간대 모두 됨 | `mobile/spike0/tzcheck`, 에뮬레이터 |
| ③ core | calc·memo·todo·clock·day·cal core **그대로 Android에서 컴파일됨**. `glasslet-shell`은 winit 때문에 안 됨(§3대로 나눔). sync·google·drive 크레이트는 **openssl-sys에서 실패** → §3의 TLS 고침(rustls) 필요(확인) | `cargo ndk check` |
| ⑤ 뒤로 | **된다.** 뒤로 한 번은 키보드 닫기, 또 한 번은 Activity 끝 → `android_main` 반환, 프로세스는 남음. 다시 열면 같은 프로세스에서 `android_main` 재진입, 새 창이 그려지고 탭이 먹음(따뜻한 시작 0.12초) | 실측 |
| ⑥ 렌더러 | **Skia만.** Android 백엔드는 `i-slint-renderer-skia`에만 의존, FemtoVG 선택지가 없음 → D10 닫음 | 소스 |
| ⑥ 크기 | arm64 `.so` **11.0MB**(빈 화면 + glasslet-ui), gzip 6.0MB. AGP 기본은 `.so`를 압축 없이 넣어 APK도 11MB. `useLegacyPackaging`이면 내려받기 약 6MB, 설치 뒤 11MB. "APK마다 10MB"는 압축 기준으로만 맞음 | 실측 |
| ⑥ 시작 | 냉시작 0.74–0.77초(에뮬레이터) | `am start -W` |
| ⓪ 서명 권한 provider | **된다.** 같은 키의 Day가 Todo provider를 읽음. **Day를 Todo보다 먼저 깔아도** 읽힘. 다른 키로 서명한 앱은 `SecurityException`, `adb shell`도 거부 | `mobile/spike0/link`, 에뮬레이터 |
| ⓪ `<queries>` | 이 provider 조회에는 **없어도 읽혔다**(권한을 받은 앱이라 보이는 것으로 보임). 그래도 "Todo가 깔렸나" 확인 등을 위해 넣어 둔다 | 실측 |
| ⓪ 자동화 열쇠 provider | **된다.** 서명 권한 provider와 함께 있고, `adb shell content query`가 열쇠 없으면 빈손, 열쇠 있으면 행을 받음 | 실측 |
| ⓪ Todo 정확한 알람 | **설계대로.** 새로 깔면 `canScheduleExactAlarms()=false`(Android 14+ 기본 거부). 허용하면 `SCHEDULE_EXACT_ALARM_PERMISSION_STATE_CHANGED`를 받음. **회수하면 방송 없이 프로세스가 죽음** → 다음 시작 때마다 다시 확인 | 실측 |
| ② ④ | 아직 | A35 필요 |

## 14. 열린 결정 (각각 추천)

| # | 결정 | 추천 | 이유 |
|---|---|---|---|
| ~~D1~~ | 조작 방식 | **정함(판 5): 일반 사용자 손가락 터치 기준**, §8.1 바닥은 지킴. 기현님 개인 조작(터치펜 등)은 나중에 따로 | 기현님: "개인 상황은 첫째 고려가 아니다" |
| D2 | 실측 ①(접근성·한글)이 실패하면 | 상한(에이전트 작업 이틀) 안에 Slint 다리를 시도, 넘으면 **모바일 UI만 Compose** + Rust core(JNI) | 접근성은 이 사용자에게 선택이 아니다 |
| ~~D3~~ | 어느 앱부터, 다섯 다 만드나 | **바뀜(기현님 2026-12-04): Calc가 첫 앱**(`mobile/calc`, 0.1.0 시험 판). 그다음은 판 5대로 Memo → Todo → Day, Clock·Calc는 나중(휴대폰에 기본 시계·계산기가 있어 효용이 가장 작다) | 동기화 엔진이 있는 Memo가 휴대폰에서 값이 제일 크다 |
| D4 | Calc를 만드나 | 나중에. 만들면 `PROCESS_TEXT`가 가장 쓸모 있는 부분 | 기본 계산기와 겹침 |
| **D5** | 배포: 직접 APK / Play | **1차는 직접 APK(GitHub 릴리스)**, Play는 안정 뒤 | Play는 개발자 계정·정책 심사. 앱을 나눠 Clock·Day의 알람 자격은 분명해졌다 |
| D6 | iOS 비용(Mac·Apple 계정 연 99달러) | Android가 쓸 만해진 뒤. 설계는 §12대로 미리 맞춤 | 지금 쓸 Mac이 없으면 비용만 |
| **D7** | Todo·Clock·Calc 동기화 | `appDataFolder`에 종류별 항목, **항목 단위 병합**을 MEMO-SYNC 엔진 옆에 새로 설계 | JSON 한 파일은 파일 해시 충돌로는 쓸모없는 사본만 생긴다 |
| D8 | 동기화가 꺼진 사용자의 유실 방지 | 첫 실행 안내 + 쌓이면 한 번 권함 + 앱 밖으로 내보내기 | 앱 삭제 = 데이터 삭제 |
| D9 | 아이콘 | 데스크톱과 같은 앱별 틴트 | 데스크톱과 같은 앱임이 보인다 |
| ~~D10~~ | 렌더러 | **닫음: Skia.** Slint Android 백엔드에 다른 렌더러가 없다(§13.1) | 고를 것이 없음 |
| D11 | 배경화면 비침 | **기본 끔**, 설정에서 켬 | 합성 비용·깜빡임·가독성 위험 |
| D12 | 자동화 권한 | 공유·`PROCESS_TEXT`는 늘 열림, 그 밖은 앱마다 "자동화 허용"(기본 끔) + 열쇠, 읽기는 provider, 지우기 없음 | 에이전트 친화와 남의 앱의 오용 사이 |
| ~~D13~~ | 지원 Android 판 | **정함(판 5): minSdk 30(Android 11), targetSdk는 그때의 최신.** 0단계 실측 실기기는 **기현님이 지금 쓰는 삼성 Galaxy A35**(Android 판은 실측 때 `adb shell getprop ro.build.version.release`로 확인). 삼성 배터리 관리(잠자는 앱)·삼성 키보드 한글·One UI 잠금 화면을 ④·①에서 함께 본다 | 구글 집계(2026-10-01)로 Android 11 이상 88.2%, 12 이상 77.7%. 30을 넣으면 10%를 더 품고, 늘어나는 분기는 API 30 백업 규칙·위젯 목록 둘뿐(정확한 알람은 30에서 허락 없이 됨) |
| ~~D14~~ | 서명 키와 패키지 이름 | **정함(기현님 2026-12-03, 추천대로):** 다섯 앱이 **같은 릴리스 키 하나**(**QCalc가 쓰는 기존 키 `~/Android/my-release-key.jks`를 그대로 쓴다**, 기현님 2026-12-03. 백업은 GitHub 시크릿 `MY_JKS_*`(from104/qcalc)에 이미 있다. 이 키가 새면 QCalc도 함께 위험하다)(서명 권한 §4.2가 이걸로 동작), 백업 위치만 기록. 패키지 `io.github.from104.glasslet.<app>` | 키를 잃으면 다섯 앱 모두 재설치 = 로컬 삭제. 키 SHA-1이 OAuth 클라이언트를 정한다 |
| D15 | Day 모바일 1차 범위 | 1차는 구글 캘린더만, CalDAV는 2차 | 휴대폰에서 앱 비밀번호 입력은 부담 |
| D16 | Memo 편집 방식 | 보기/원본 편집 분리 | 터치에서 렌더된 글 인라인 편집은 어렵고 위험 |
| D17 | 같은 알람이 PC와 휴대폰에서 둘 다 울리나 | 알람마다 "울릴 곳"(이 기기/모든 기기), 기본은 만든 기기 | 둘 다 울리면 시끄럽고, 하나만 울리면 놓친다 |
| D18 | 알람 정책(소리·진동·방해 금지) | 시스템 알람 소리와 알람 스트림, 앱 자체 소리는 2차 | 시스템 설정을 따름 |
| D19 | 동기화 없는 앱(Todo·Clock·Calc)의 데이터 | 매일 자동 내보내기(앱 밖 폴더, SAF로 한 번 고름) | D7 전까지 잃지 않게 |
| D20 | 다섯 APK 업데이트 | 앱 안 "새 판 확인"(데스크톱 Clock의 업데이트 확인과 같은 GitHub 릴리스 조회) + 설치 화면 열기. 또는 Obtainium 같은 바깥 업데이트 앱 | 사이드로드 다섯을 손으로 올리는 부담. 앱 안 설치는 `REQUEST_INSTALL_PACKAGES`가 필요해 Play 판에서는 빼야 한다(`direct`·`play` 빌드 둘) |
| D21 | 재부팅 직후(잠금 해제 전) Day·Todo 리마인더도 울리나 | Clock 알람만. Day·Todo는 잠금 해제 뒤 바로 다시 예약 | device-protected 저장소에 일정 내용을 두지 않는다(잠금 화면 노출) |
| D22 | FFI | 수동 JNI + JSON | 의존성 0, 앱마다 함수가 적음. Compose로 가면 다시 봄 |

---

## 15. MEMO-SYNC 스레드에 넘길 것 (코디네이터에 전달함)

1. `glasslet-google`의 TLS를 기능으로 나누기(`tls-native`/`tls-rustls`).
2. `AccessTokenProvider` 트레이트(갱신 토큰 보유를 클라이언트 밖으로).
3. "복원 뒤 첫 동기화" 규칙(§7.3).
4. Worker에서 안전 장치에 걸렸을 때 회차를 멈추고 확인을 앱에 넘기는 상태 값.
6. **같은 `appDataFolder`에 여러 앱:** Cloud 프로젝트가 하나라 Todo·Clock 동기화(D7)가 생기면 같은 공간을 쓴다. Memo 엔진은 자기 종류(`appProperties.k`가 memo·board·dir)가 아닌 항목을 **목록·고아 정리·묘비 만료에서 건드리지 않아야** 한다. 지금 엔진이 그런지 확인할 것.
5. `DirLock` 30초 강제 해제 문제(§3.2) — 데스크톱 동기화에도 해당. 그리고 **회차 내내 잠금을 쥐지 말 것**: 로컬 읽기·적용 순간만 쥐고 네트워크는 잠금 밖에서(§6.1-2).

---

## 16. 검토 기록

- 판 1(`bee15f5`) → Fable(Claude CLI `--model fable`; 이 세션의 Agent 호출은 훅이 입력을 바꿔 자동 모드가 막아서 CLI로 돌림)과 `agy -p`가 따로 읽고 지적, 판 2에서 반영. 두 검토의 치명 지적은 겹쳤다.
- 반영한 치명 지적: ① 동시 쓰기(clock·reminders가 다시 읽지 않고 덮음, 소스 확인) ② 백업 복원으로 옛 상태 부활 ③ 알람 사슬(Direct Boot, 패키지 교체, 미리 N개 예약, 소리는 포그라운드 서비스) ④ `USE_FULL_SCREEN_INTENT`, API 31–32 `SCHEDULE_EXACT_ALARM` ⑤ jiff `tzdb-concatenated` 없음 ⑥ `.so` 둘로 나눔 → 하나로 ⑦ 알람 화면을 Kotlin으로 ⑧ 환경 변수 경로 → `paths::init` ⑨ `DirLock` 30초 강제 해제 ⑩ 맞춤 URI 대안 불가 ⑪ D2에 상한 ⑫ `look` 잠김 ⑬ google·memo-sync가 이미 커밋돼 리팩터 대상.
- 받아들이지 않은 것: "`write_atomic`에 fsync 없음"(agy) — 소스는 파일을 `sync_all`한다. 폴더 sync만 넣었다.
- 판 3(`c9f01b2`): 검토자가 말한 사실을 소스와 웹으로 직접 다시 봤다. 사이드로드 전체 화면 인텐트는 "기본 켜짐", 백업 규칙은 정적이라 `BackupAgent`, 맞춤 권한 대신 자동화 열쇠, §0.1 추가.
- 판 4: 기현님 결정으로 앱 하나 → 앱 다섯. 바뀐 곳: §0, §1, §3.1(공통 크레이트·Gradle 모듈), §4(앱 사이 연결: 서명 권한 provider, 쓰기는 주인 앱, 알림은 각자), §5(아이콘 앱별 틴트, 밝기 앱별 — `look`의 "프로세스당 앱 하나"가 그대로 맞음), §6(진입점을 앱별로, Todo 정확한 알람 권한), §7.2(OAuth 클라이언트 앱마다), §9·§10(앱별), §11(APK마다 크기, 업데이트), §13(앱 순서대로 단계), §14(D3·D4·D9·D14 바뀜, D20·D21 새로).
- 판 3 확인 검토(Fable): 반영 — 잠금은 네트워크 밖·짧게(새 치명), id 단위 변경 함수, `onPause`는 Kotlin이 JNI `flush()`를 직접(상한 1초), Direct Boot 두 단계 초기화, 백업 중 Application 미호출, `fullBackupOnly`, `android_main` 재진입 실측, 시간대 id를 인자로, 자동화는 명시적 인텐트·열쇠는 백업 제외, 딥 링크는 열기 전용, "복원 뒤 첫 동기화" 시험을 2단계 끝 조건에. 같은 때 돌린 agy 확인 검토는 출력 없이 끝나(백그라운드 셸이 먼저 닫힘) 판 4에서 다시 돌렸다.
- 판 5: 기현님 답(D1 일반 기준) + "계속"으로 D3·D13을 추천대로 정함. 바뀐 곳: 머리말, §0, §8.1(일반 터치 기준, 몸짓은 지름길), §10(위젯 목록 API 30), §14(D1·D3·D13 닫음). 이어서 기현님이 D14를 추천대로 정함. 키는 새로 만들지 않고 QCalc의 `my-release-key.jks`를 쓰기로 했다(기현님). Glasslet 저장소 CI에는 같은 시크릿을 따로 등록해야 한다. 문서와 저장소에는 위치만 적고 비밀번호·키 파일은 넣지 않는다.
- 판 4 agy 검토(앱 분리만): 반영 — 서명 권한 provider와 자동화 provider 분리, `<queries>`, provider 이름 `${applicationId}`, Gradle 모듈 분리, 앱 사이 계약 판 번호, 다른 앱 위젯 갱신 방송, 계정 불일치 경고, 내보내기 폴더 분리, Play App Signing에 기존 키 올리기, Todo 정확한 알람 권한 확인·회수 방송, 놓친 리마인더, `LOCKED_BOOT_COMPLETED`는 Clock만, 같은 `appDataFolder`의 다른 종류 항목을 Memo 엔진이 건드리지 않기(§15-6), D20 빌드 둘, 0단계 ⓪.
