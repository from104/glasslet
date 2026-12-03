# Glasslet 모바일 설계 (설계만, 구현 없음)

2026-12-03. 기현님이 정한 방향(코디네이터 경유): 데스크톱의 Rust core 크레이트를 그대로 쓰고, UI는 Slint, **Android 먼저, iOS는 나중**, 앱 다섯 개가 아니라 **탭이 있는 "Glasslet" 앱 하나**, 터치 우선으로 다시 그림(여러 창·항상 위·오른쪽 클릭 없음), OS 위젯과 알림은 얇은 네이티브 덧대기(shim), 동기화는 Memo와 같은 **구글 드라이브 `appDataFolder`**(같은 Google Cloud OAuth 프로젝트), 글래스는 싸게 흉내 낸다.

표기: **확인**은 출처나 실측이 있는 것, **미확인**은 아직 아무도 본 적 없는 것. 미확인을 ✓로 적지 않는다(UX-GUIDELINES §7).

---

## 0. 한 장 요약

- 새 크레이트 둘: `glasslet-mobile`(Slint 화면 + 탭, Android `cdylib`), `glasslet-mobile-bg`(UI 없는 백그라운드 진입점, JNI). 기존 core 크레이트(`calc-core`·`memo-core`·`todo-core`·`day-core`·`cal-core`·`clock-core`)는 **코드 수정 없이** 쓴다. 바꿀 곳은 `glasslet-shell`의 플랫폼 구멍 두 곳(비밀 저장, 폴더)과 TLS·시간대 기능 선택뿐이다(§3).
- Android 프로젝트는 Gradle + `cargo-ndk`. Kotlin은 **얇게**: 알람 예약, 알림, 위젯 그리기, 공유 받기, 구글 로그인 창. 판단·계산·파일 쓰기는 전부 Rust(§6).
- **착수 전 실측 셋(가부 결정):** ① Slint Android 화면이 TalkBack·스위치 접근·음성 접근에 보이는지, 한글이 줄 안에서 조합되는지 ② Android OAuth 클라이언트와 데스크톱 클라이언트가 **같은 `appDataFolder`를 보는지** ③ APK 크기(§11). ①이 실패하면 "UI는 Slint"를 다시 정한다(§2.3).
- 열린 결정 12개, 각각 추천 포함(§14). 가장 먼저 필요한 답: **기현님이 휴대폰을 무엇으로 조작하는가**(§14 D1).

---

## 1. 범위

| 넣음 | 안 넣음(1차) |
|---|---|
| 탭 다섯: Memo · Todo · Day · Clock · Calc | 여러 창, 항상 위, 창 위치 기억, 코르크 보드의 자유 배치 |
| 각 탭의 핵심 화면(목록·편집·보기) | 데스크톱 트레이, 전역 단축키 |
| 알람·리마인더 알림, 위젯 2종 | 오른쪽 클릭, 호버(대신 길게 누르기+⋯ 단추, §8) |
| 드라이브 동기화(Memo는 MEMO-SYNC-DESIGN 그대로), Day는 구글 캘린더 API | iOS(§12, 2차) |
| 공유 받기·인텐트·앱 바로가기(에이전트 진입점) | 태블릿 전용 배치(넓으면 두 칸 정도만) |

---

## 2. UI 기술: Slint on Android

### 2.1 지금 상태 (확인, 2026-12-03 웹)

- Android 백엔드 `i-slint-backend-android-activity`(android-activity 크레이트 기반), Slint 1.3부터, 1.5에서 배포 경로 정리. **최소 API 26(Android 8.0)**, 예제는 `targetSdk 35`. 빌드는 `cargo-apk2` 또는 **`cargo-ndk` + Gradle**(Java/Kotlin 코드를 넣으려면 이쪽). 출처: [Slint Android 문서](https://docs.slint.dev/latest/docs/slint/guide/platforms/mobile/android/).
- 1.15(2026-02): Android·iOS **안전 영역과 가상 키보드 영역** 지원. 출처: [1.15 블로그](https://slint.dev/blog/slint-1.15-released).
- iOS: 1.12(2025-06) 기술 미리보기 → 1.18.1에서 Metal GPU 렌더링 버그 수정·120Hz → **1.19.0(2026-11-16) C++에도 iOS 추가**. 구현은 winit 백엔드 + Skia(Metal). macOS·Xcode가 있어야 빌드. iOS 27은 UIKit scene 생명주기를 요구하고 Slint의 `SlintWindowSceneDelegate`가 그걸 준다. 출처: [Slint iOS 문서](https://docs.slint.dev/latest/docs/slint/guide/platforms/mobile/ios/), [CHANGELOG](https://github.com/slint-ui/slint/blob/master/CHANGELOG.md).
- 주의: 위 문서 링크는 `/latest/` 이고 페이지가 "다음 판(미출시)"이라고 표시한다. 우리 저장소는 **Slint 1.19.1 + Glasslet 패치**(`vendor/slint`)다. 1.19 기준으로 다시 확인할 것: iOS가 Rust에서 아직 "미리보기"인지, Android **뒤로 가기 키가 Slint의 어떤 키로 오는지**(미확인).

### 2.2 우리 패치와의 관계

- `vendor/slint`의 Glasslet 패치(StyledText `byte-offset-at`, `raw_text`)는 `i-slint-core`에 있어 Android에서도 그대로 쓰인다. Android 백엔드 크레이트는 crates.io 판을 쓰되 같은 1.19.1에 맞춘다(`[patch]`가 core를 바꾸므로 버전이 어긋나면 빌드가 깨진다) — 미확인.
- Qt 백엔드·winit 패치(`vendor/winit`)는 모바일과 상관없다. Android는 winit을 쓰지 않는다(android-activity 직접). iOS는 winit을 쓴다 → iOS에서는 우리 winit 패치가 들어가는지 따로 봐야 한다.

### 2.3 가부 실측 ①: 접근성과 한글 (착수 전에)

규칙 "시스템 접근성 먼저, 앱 안 대체물 금지"(CLAUDE.md, UX-GUIDELINES §0-2)는 모바일에서 이렇게 읽힌다: **TalkBack, 스위치 접근(Switch Access), 음성 접근(Voice Access), 글자 크기, 애니메이션 끄기**가 앱에 닿아야 한다.

- Slint는 데스크톱에서 AccessKit으로 접근성 트리를 낸다. **Android 백엔드가 접근성 노드를 Android에 내보내는지는 찾지 못했다 → 미확인.** 1.18에 "텍스트 입력 내용을 보조 기술에 노출" 항목이 있으나 플랫폼이 적혀 있지 않다.
- 한글: Android 백엔드는 `InputConnection`으로 IME를 받고 1.12에서 "포커스가 바뀌면 조합 중 글자 확정"이 고쳐졌다(확인, CHANGELOG). Gboard·삼성 키보드 한글이 **줄 안에서 조합**되는지는 미확인.
- 실측 방법: Slint 예제(gallery)를 에뮬레이터와 실기기에 올리고 ① TalkBack으로 단추 이름을 읽는가 ② 스위치 접근이 단추를 하나씩 짚는가 ③ 음성 접근 "번호 보기"에 단추가 잡히는가 ④ Gboard·삼성 키보드 한글 조합 ⑤ 시스템 글자 크기 200%.
- **실패하면(대안, 추천 순):** (a) Slint 상류에 Android 접근성 다리를 기여하거나 우리 vendor 패치로 단다(AccessKit에 Android 어댑터가 있으면 연결) (b) 글을 쓰는 칸만 네이티브 `EditText`로 띄우는 혼합 (c) 모바일 UI만 Jetpack Compose로. (c)는 "Logic only in core" 규칙은 지키지만 UI 코드가 두 벌이 된다.

---

## 3. 크레이트: 정말 "그대로"인가

Android 타깃(`aarch64-linux-android`)이 이 PC에 설치되어 있지 않아 `cargo check`는 하지 않았다. 아래는 의존성을 읽고 판단한 것이다(전부 **미확인**, 착수 첫날 `cargo check --target aarch64-linux-android -p …`로 확정).

| 크레이트 | 판단 | 할 일 |
|---|---|---|
| `glasslet-cal-core` | 그대로 | serde_json뿐 |
| `glasslet-calc-core` | 그대로 | bigdecimal, serde_json. 환율 받기는 앱 쪽(ureq) |
| `glasslet-memo-core` | 그대로 | 원자적 저장은 shell(`window` 끔) |
| `glasslet-todo-core` · `glasslet-day-core` · `glasslet-clock-core` | **기능만 바꿈** | jiff `tz-system`이 Android의 tzdata(`/apex/com.android.tzdata/…`, 하나로 이어 붙인 형식)를 읽는지 미확인. 안 되면 모바일 크레이트에서 jiff `tzdb-bundle-always`(또는 `tzdb-concatenated`)를 켠다. core 코드는 그대로 |
| `glasslet-shell` (`default-features = false`) | **플랫폼 구멍 둘** | ① `secrets.rs`: Android는 `cfg(all(unix, not(macos)))`에 걸려 `secret-tool`을 부른다 → 런타임에 실패. Android 구현(Keystore로 감싼 값, JNI) 추가 ② `paths.rs`: 환경 변수 `GLASSLET_CONFIG_DIR`/`GLASSLET_DATA_DIR`/`GLASSLET_STATE_DIR`를 이미 읽으므로 **앱 시작 때 Android `filesDir` 아래로 설정**하면 코드 수정 없음 |
| `glasslet-day-sync` | **TLS 바꿈 + 로그인 바꿈** | `ureq` `native-tls`는 Android에서 OpenSSL을 크로스 빌드해야 한다 → 모바일은 `rustls`(+ 플랫폼 인증서 검증) 기능으로. 루프백 OAuth 로그인은 모바일에서 쓸 수 없다(§7.2) → 로그인만 플랫폼 트레이트로 |
| `glasslet-google`·`glasslet-memo-sync` (MEMO-SYNC-DESIGN §2, 아직 없음) | 설계 단계에서 맞춤 | 로그인과 비밀 저장을 **트레이트로** 받게 해 달라고 그 스레드에 요청(§7.3) |
| `glasslet-ui` | **부품 추가** | 터치 부품(§8.3)을 같은 크레이트에 더한다. 데스크톱 부품은 그대로 |
| 각 앱 크레이트(`glasslet-memo` 등) | 안 씀 | 창·트레이·데스크톱 전제라 모바일은 새 화면. 공통 상태 로직이 앱 크레이트에 숨어 있으면 core로 올린다(규칙 "Logic only in core") |

`glasslet-shell::reminders`(리마인더 파일)는 모바일 알림의 원천이 된다(§6).

---

## 4. 앱 하나, 탭 다섯

- 앱 이름 "Glasslet", 패키지 `dev.glasslet.app`(가칭, D5와 묶임).
- 아래 탭 막대: **Memo · Todo · Day · Clock · Calc**. 마지막 탭을 기억한다. 탭 전환은 `Motion.move`로 옆으로 미끄러짐(움직임 줄이기면 페이드만).
- 탭마다 데스크톱 앱의 **첫 화면 하나**를 모바일 모양으로:
  - Memo: 목록(검색·초성) → 메모 보기/편집 한 화면. 보드는 "폴더" 목록으로. md 토글 그대로.
  - Todo: 오늘/목록, 빠른 추가 줄, 완료 체크.
  - Day: 일정 목록(아젠다)이 첫 화면, 월·주 보기는 위 단추로(DAY-GCAL 메모: 월/주/4일/일). 휴대폰은 폭이 좁아 **아젠다 + 월**을 먼저, 주·4일은 가로 모드에서.
  - Clock: 알람 목록, 타이머, 세계 시각. 울림은 §6의 전체 화면 알림.
  - Calc: 키패드 + 기록. 데스크톱 Calc와 같은 키 배치(세로), 가로면 공학 키.
- 같은 앱 안이라 탭 사이 연결이 쉬워진다: Clock의 "메모로 보내기", Todo 마감의 Day 표시, Day 알림 → Todo(이미 데스크톱에 있는 연동을 화면 이동으로).

---

## 5. 모양: 글래스를 싸게, 틴트 여섯, 탭마다 밝기

- **글래스는 그린다(규칙 그대로).** 반투명 채움 + 선형 그라데이션 + 원형 빛 번짐 하나. 블러·실시간 셰이더 없음, 프레임마다 다시 그리는 배경 없음(배터리).
- **진짜 비침은 하나만 해 본다:** Android 테마 `windowShowWallpaper=true`면 앱 뒤로 **홈 배경화면이 그대로 보인다**(블러 없이). 데스크톱의 "진짜 투명 창"과 같은 느낌을 공짜로 얻는다. Slint Android 표면이 알파를 내보내는지 미확인 → 실측 ③과 함께. 안 되면 틴트 색 종이 바탕.
- 낮은 불투명도의 글자 판(`Look.plate`)과 대비 4.8 목표 그대로. 배경화면이 밝든 어둡든 읽혀야 한다.
- **틴트 여섯**(`glasslet_shell::tint::TINTS`, `Tints.all`) 그대로. 탭마다 틴트, 메모마다 틴트(데스크톱과 같은 저장값 → 동기화돼도 같은 색).
- **밝기: 탭마다 자동/라이트/다크**(`<app>/look` 그대로, 예: `memo/look`). 자동은 Android `uiMode`(시스템 다크 테마)를 따른다 → shell `look`에 모바일 입력 하나 추가. 라이트는 스티커 종이 색(`Look.paper`).
- 아이콘: 통합 앱이라 하나. 다섯 앱이 이미 amethyst·autumn·ocean·azalea·forest를 쓰므로 남은 **grey** 또는 다섯 색 조각(D9).

---

## 6. 백그라운드 진입점: 로직이 Kotlin으로 새지 않게

Slint 화면(Activity)이 떠 있지 않을 때도 도는 것들이다. **원칙: Kotlin은 받고 넘기기만, 판단은 Rust.** 두 다리 중 하나를 쓴다.

- **(가) JNI로 UI 없는 Rust 부르기:** `glasslet-mobile-bg`(Slint 없음, core + shell만)를 `System.loadLibrary`로 올려 함수 몇 개를 부른다. 결과는 JSON 문자열.
- **(나) 파일:** Rust가 써 둔 **스냅샷**(위젯용)이나 **받은 편지함**(Kotlin이 쓴 요청, 다음 Rust 실행 때 처리)을 읽고 쓴다.

| 진입점 | Android 장치 | 다리 | Rust가 하는 일 |
|---|---|---|---|
| 알람 울림 | `AlarmManager.setAlarmClock`(시계 앱) → BroadcastReceiver → 전체 화면 알림 | (가) | `next_alarms(now)` 계산(clock-core), 울린 뒤 다음 것 예약 목록 반환 |
| Day·Todo 리마인더 | 같은 예약, 알림 | (가) | shell `reminders` 파일을 읽어 다가오는 N개를 반환 |
| 부팅·시간대·시각 변경 | `BOOT_COMPLETED`, `TIMEZONE_CHANGED`, `TIME_SET` | (가) | 위와 같은 목록을 다시 계산 → Kotlin이 전부 다시 예약 |
| 알림의 "완료"·"10분 뒤" | 알림 액션 → Receiver | (가) | todo-core 완료 / clock-core 다시 울림 — 데스크톱 Clock의 완료 단추와 같은 함수 |
| 위젯 그리기 | App Widget(RemoteViews) | (나) | 데이터가 바뀔 때마다 `widget/*.json` 스냅샷을 원자적으로 씀. Kotlin은 글자만 배치 |
| 공유 받기·인텐트·바로가기 | Activity(화면 없이 처리 가능) | (가) | 새 메모/할 일 만들기, 계산 — CLI와 같은 동작(§9) |
| 주기 동기화 | `WorkManager` 주기 작업(최소 15분, 네트워크 조건) | (가) | `memo-sync`·`day-sync` 한 회차 |

- 알람은 **`setAlarmClock`**(시계 앱 용도, 도즈에서도 정확, 상단에 알람 아이콘)을 쓴다. 권한은 `USE_EXACT_ALARM`(시계·캘린더 앱은 설치 때 부여)과 Android 13+ `POST_NOTIFICATIONS`(사용자 동의). 출처: [Android 14 정확한 알람 변경](https://developer.android.com/about/versions/14/changes/schedule-exact-alarms), [알람 예약](https://developer.android.com/training/scheduling/alarms). Play 정책상 `USE_EXACT_ALARM` 심사가 있다(배포 방식 D5와 묶임). 2026년 Android 16+의 추가 변경은 못 찾음 → 미확인.
- **같은 파일을 두 프로세스가 쓰지 않게:** Activity와 Receiver는 같은 앱 프로세스에서 돈다(Android 기본). 동기화 작업과 화면 편집이 겹치는 것은 shell의 원자적 저장 + memo-sync의 "올리기 직전 해시 재확인"으로 막는다(MEMO-SYNC §4). 별도 프로세스를 만들지 않는다.

---

## 7. 동기화 (모바일에서 다른 것만)

Memo 엔진·드라이브 모양·묘비·충돌·안전 장치는 [MEMO-SYNC-DESIGN.md](MEMO-SYNC-DESIGN.md) §4~§6을 **그대로** 따른다. 그 문서는 다른 스레드에서 쓰는 중이라(아직 커밋 전) 여기 다시 적지 않는다. 아래는 모바일에서 **달라지는 것**뿐이다.

### 7.1 무엇이 어디로

| 탭 | 동기화 | 상태 |
|---|---|---|
| Memo | 드라이브 `appDataFolder`, MEMO-SYNC 엔진 | 설계 있음 |
| Day | 구글 캘린더 API 직접(`day-sync`, DAY-DESIGN §31) | 데스크톱 구현 있음 |
| Todo · Clock(알람·세계 시각) · Calc(기록·변수) | **설계 없음** | D7: MEMO-SYNC 엔진을 일반화해 같은 `appDataFolder`에 `k = todo/clock/calc` 항목으로 |

### 7.2 로그인 (가부 실측 ②)

- 데스크톱의 **루프백 리디렉트**는 모바일에서 쓰면 안 된다(구글이 모바일 루프백을 폐기, 확인: [Desktop OAuth 문서](https://developers.google.com/accounts/docs/OAuth2InstalledApp)). Android는 **`AuthorizationClient`**(Google Identity Services)로 범위를 받는다. 필요한 것: 같은 Cloud 프로젝트에 **Android 유형 OAuth 클라이언트**(패키지 이름 + 서명 SHA-1). 출처: [Android 권한 부여](https://developer.android.com/identity/authorization).
- **`appDataFolder`가 Android 클라이언트와 데스크톱 클라이언트 사이에 공유되는가: 미확인.** 공식 문서는 "앱만 접근"이라고만 하고, 커뮤니티에는 "프로젝트 단위"와 "클라이언트·서명 단위"가 엇갈린다([appdata 문서](https://developers.google.com/workspace/drive/api/guides/appdata)). **이것이 동기화 설계 전체의 전제다.** 실측: 데스크톱으로 파일 하나 올리고, Android 클라이언트로 같은 계정 `files.list(spaces=appDataFolder)`.
  - 공유되면: 계획대로.
  - 안 되면(대안, 추천 순): (a) 모바일도 **데스크톱 유형 클라이언트 + 맞춤 URI 스킴**(점이 들어간 `dev.glasslet.app:/oauth`) — 구글이 허용하는지 실측 (b) 범위를 `drive.file`로 바꾸고 보이는 폴더 "Glasslet"을 씀(사용자 드라이브에 보임, 데스크톱도 함께 바꿔야 함 → MEMO-SYNC 스레드와 다시 맞춤).
- 갱신 토큰: `AuthorizationClient`는 보통 **접근 토큰만** 준다(서버 인증 코드를 따로 요청하지 않으면). 앱이 열릴 때·작업 때마다 조용히 다시 받는다 → 키체인에 갱신 토큰을 두는 데스크톱 모델과 다르다. shell `secrets`의 Android 구현은 Day의 CalDAV 앱 비밀번호 같은 것만 담는다.

### 7.3 데스크톱과 다른 규칙

- **3분 주기 없음.** 앱이 앞에 있을 때만 MEMO-SYNC §7의 주기를 쓰고, 뒤에서는 WorkManager 15분 이상(OS가 늦출 수 있음). 앱을 열 때·메모 저장 5초 뒤는 그대로.
- **OS 자동 백업이 동기화 상태를 되살리면 안 된다.** Android 자동 백업(구글 드라이브 백업)이 `sync.json`·추적 표를 새 기기에 복원하면 엔진이 "이 기기에 있었는데 없어졌다 = 지웠다"로 읽을 수 있다 → **데이터 유실 경로.** `dataExtractionRules`로 동기화 상태 폴더(`state/`)는 백업에서 뺀다. 메모 본문은 백업에 남겨도 된다(첫 동기화 = 합집합이라 안전).
- **앱을 지우면 로컬 데이터가 사라진다.** 동기화가 꺼져 있으면 영구 유실 → 첫 실행과 설정에 "드라이브 동기화를 켜면 휴대폰을 바꿔도 남는다" 안내, 동기화가 꺼진 채 메모가 N개 넘으면 한 번 권함. 끄고 켤 수 있는 내보내기(zip을 공유)도 둔다.
- MEMO-SYNC 스레드에 부탁할 것(그 문서가 정해질 때): `glasslet-google`의 로그인을 **"접근 토큰을 주는 것" 트레이트**로, 비밀 저장을 shell `secrets` 뒤로. 그러면 엔진은 모바일에서 손대지 않는다.

---

## 8. 터치 우선 다시 그리기 — 스위트 규칙을 모바일로

### 8.1 입력: 기현님이 휴대폰을 어떻게 쓰는가가 먼저

데스크톱 규칙의 뿌리는 "오른발 마우스, 입의 젓가락"이다. 휴대폰 조작 방식은 **모른다** → D1. 어느 쪽이든 지키는 바닥:

- **모든 동작은 한 번 탭으로 닿는다.** 길게 누르기만, 밀기(스와이프)만, 두 손가락, 끌기, 시간 맞추기가 **유일한 길**인 동작은 없다. 밀어서 지우기가 있으면 같은 것이 ⋯ 메뉴에도 있다.
- 누르는 곳은 **48dp 이상**, 서로 8dp 떨어짐(Android 권장; 데스크톱 28px보다 크다).
- **하드웨어 키보드가 붙으면** 데스크톱의 한 키 단축키가 그대로 산다(같은 key id를 core로 보냄). 고정 키는 Android 접근성의 고정 키가 해 주는지 실측, 앱 안 대체물 금지(UX §3).
- 스위치 접근·음성 접근으로 모든 단추에 닿는다(§2.3).

### 8.2 UI-CHECKLIST 항목별 대응

| 데스크톱 항목 | 모바일 |
|---|---|
| §1 뒤로 가기 단추 | 화면 위 뒤로 화살표 **와** 시스템 뒤로(제스처·단추). 시스템 뒤로 = Esc: 맨 위 것 하나만 닫음 → 팝업 → 편집 → 화면 → 탭 첫 화면 → 앱 뒤로 보냄. 예측형 뒤로(predictive back) 미리보기는 2차 |
| §1 바깥 클릭 닫기, 다시 누르면 닫기, 한 번에 팝업 하나 | 그대로(바깥 탭) |
| §1 제목 띠 클릭·포커스 잃음 | 해당 없음(창 하나). 앱이 뒤로 가면 열린 팝업 닫고 저장 |
| §2 오른쪽 클릭 메뉴 | **행마다 ⋯ 단추**(늘 보임) + 길게 누르기(같은 메뉴, 보조) |
| §2 더블클릭 열기 | 한 번 탭 = 열기. 고르기는 선택 모드에서 |
| §2 여러 개 고르기(Ctrl/Shift) | 위 막대 "선택" 단추 → 체크 동그라미, "모두 선택", 일괄 동작 막대. 길게 누르기로도 들어감 |
| §2 끌기 | 순서 바꾸기는 ⋯ "위로/아래로" + 손잡이 끌기(보조) |
| §2 호버·툴팁 | 없음. 아이콘만 있는 단추는 `accessible-label` 필수, 처음 쓰는 단추엔 글자 함께 |
| §2 휠 스크롤 | 터치 스크롤 + 키보드 붙으면 화살표·PgUp/Dn |
| §3 키보드 길, F1 도움말 | 하드웨어 키보드일 때 그대로. 도움말은 설정 안 페이지 |
| §4 글자 크기 200%, 대비, 움직임 줄이기, IME | Android 글자 배율을 Slint에 넘김(미확인), **"애니메이션 삭제"**(`ANIMATOR_DURATION_SCALE = 0`)·접근성 "애니메이션 없애기"를 `Look.system-reduce-motion`으로 |
| §5 `@tr`, `strings.tsv`, 날짜 형식 | 그대로(같은 표). 언어 기본값은 시스템 언어 |
| §6 움직임 | §8.4 |
| §7 같은 부품·빈 화면 안내·지우기 = 휴지통+실행 취소 토스트 | 그대로. 토스트는 아래 탭 막대 위에 |
| §8 상태 기억, 글 잃지 않음 | 창 위치 대신 **탭·화면·스크롤·편집 중 커서**를 기억. Android는 뒤에 간 앱을 죽인다 → 글자마다(또는 0.5초 묶어) 원자적 저장, `onPause`에서 즉시 저장. 프로세스가 죽은 뒤 다시 열면 같은 화면 |

### 8.3 `glasslet-ui`에 더할 터치 부품

아래 탭 막대, 위 앱 막대(뒤로·제목·⋯), 행(⋯ 단추 + 선택 동그라미), 아래 시트(데스크톱 팝업 메뉴 대신), 떠 있는 + 단추, 선택 모드 막대, 실행 취소 토스트(기존 것 재사용), 안전 영역 여백. 데스크톱 부품과 같은 파일 묶음에 두되 `@glasslet-ui/touch/…`로 나눈다. 앱 크레이트에 복사본을 만들지 않는다(UX §8).

### 8.4 움직임

- `Motion`·`Ease` 토큰 그대로(press 70 · hover 110 · pop 150 · move 220 · calm 280). 아래 시트·페이지 = `move`, 메뉴·토스트 = `pop`.
- 시스템 "애니메이션 배율 0" 또는 "애니메이션 없애기" → `move`·`shift` 0(페이드·색은 남김), 앱 설정 "애니메이션 끔" → 전부 0. 데스크톱과 같은 두 단계.
- 손가락을 따라가는 것(시트 끌어내리기, 스크롤)은 손가락과 같이 움직이고, 놓으면 `move`로 감속. 튕김 없음(UX §9).
- 120Hz 화면에서 끊기지 않는지 실측(Slint 1.18.1 iOS 120Hz 수정은 확인, Android는 미확인).

---

## 9. 에이전트 친화: 인텐트·공유·자동화

데스크톱의 `glasslet-cli`가 하는 일을 모바일에서는 **인텐트**가 한다. 동사와 인자 이름을 CLI와 같게 맞춰 문서 하나로 둘 다 설명한다.

- **공유 받기(`ACTION_SEND` text/plain, 이미지는 2차):** "Glasslet 메모로" / "할 일로". 화면 없이 바로 저장하고 토스트, 또는 편집 화면.
- **글자 선택 메뉴(`ACTION_PROCESS_TEXT`):** 다른 앱에서 고른 식 → Calc 결과로 바꿔 넣기, 메모로 보내기.
- **명시적 인텐트(자동화용, Tasker·MacroDroid·adb):** `dev.glasslet.app.action.MEMO_NEW`(text, folder), `TODO_ADD`(title, due), `TODO_DONE`(id), `DAY_ADD`, `ALARM_SET`(time, label), `CALC_EVAL`(expr → 결과를 `setResult`로). 쓰기 인텐트는 **서명 권한 또는 사용자가 켠 "자동화 허용"** 뒤에 둔다(아무 앱이나 메모를 지우지 못하게). 지우기 동작은 인텐트로 열지 않는다(1차).
- **딥 링크** `glasslet://memo/<id>`, `glasslet://todo/<id>`: 알림·위젯·다른 메모에서 연다.
- **앱 바로가기**(아이콘 길게 누르기): 새 메모, 할 일 추가, 타이머.
- **adb로 시험:** `adb shell am start -a dev.glasslet.app.action.MEMO_NEW --es text "…"` — 에이전트가 기기에서 검증할 길이기도 하다.
- 모든 인텐트는 §6의 (가) 다리로 Rust의 같은 함수를 부른다(CLI와 같은 코드).

---

## 10. 위젯과 알림

- **위젯 2종(1차):** "오늘"(다음 일정 2 + 오늘 할 일 3, 체크 단추) · "메모 한 장"(고른 메모 첫 줄들, 탭하면 열림). RemoteViews로 그린다(Slint 아님). 모양: 틴트 색 반투명 둥근 판, 탭의 밝기 모드를 따름. 데이터는 §6 스냅샷.
- 위젯의 체크 단추 → 알림 액션과 같은 Receiver → todo-core 완료 → 스냅샷 다시 씀 → 위젯 갱신.
- **알림 채널:** 알람(최고 중요도, 전체 화면 인텐트), 리마인더(높음), 동기화 문제(낮음: 로그인 필요, 충돌 사본 생김). 사용자가 채널마다 끌 수 있다(시스템 기능 그대로).
- 알람 울림 화면은 Slint Activity(잠금 화면 위). 끄기·다시 울림은 **큰 단추 두 개를 탭**(밀어서 끄기 없음, §8.1).

---

## 11. 크기·속도·빌드

- 목표: **APK(arm64 하나) 15MB 이하**, 첫 화면 1초 이하(중급 기기). 데스크톱 원칙 "크기를 잰다" 그대로. 렌더러는 Android 기본(FemtoVG GL 또는 Skia) 중 작은 쪽 — 실측 ③에서 둘 다 재고 고른다(D10). 글꼴은 시스템 글꼴(한글 포함)을 쓰고 넣지 않는다.
- 빌드: `cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release` → Gradle. CI에 Android 작업 하나(빌드 + core 테스트는 이미 호스트에서). NDK·Android SDK는 이 PC에 아직 없다(설치는 착수 때).
- 시험: 이 PC에서 에뮬레이터를 창 없이(`emulator -no-window`) 띄우고 `adb shell input tap/text`, `adb exec-out screencap`으로 헤드리스 sway 시험과 같은 식으로 본다. 실기기 확인(접근성, 한글 키보드, 알람 도즈)은 별도로 "미확인"이 없어질 때까지.

---

## 12. iOS (2차)

- Slint iOS는 winit + Skia(Metal), 1.19에서 C++까지 들어옴(§2.1). Rust 앱은 Xcodegen + Xcode. **macOS 빌드 기계와 Apple 개발자 계정(연 99달러)** 이 있어야 한다(D6).
- 대응: 위젯 = WidgetKit(Swift, App Group 폴더의 같은 스냅샷 JSON), 알림 = `UNUserNotificationCenter` 예약(정확한 알람은 iOS에서 제한적, AlarmKit은 iOS 26+ — 미확인), 공유 = Share Extension, 자동화 = App Intents(단축어). 로그인 = iOS 유형 OAuth 클라이언트(같은 Cloud 프로젝트) — `appDataFolder` 공유 여부는 §7.2와 같은 문제.
- 설계는 Android 덧대기와 같은 "Kotlin 자리에 Swift" 모양이라 지금 정할 것은 없다. Android 1차가 돈 다음 실측부터.

---

## 13. 단계

| 단계 | 내용 | 끝 조건 |
|---|---|---|
| 0. 실측 | §2.3 접근성·한글, §7.2 `appDataFolder` 공유, 렌더러·크기·배경 비침, core 크레이트 `cargo check` | 셋 다 통과, 또는 대안 결정 |
| 1. 뼈대 | `glasslet-mobile` + Gradle, 탭 막대, shell 경로·비밀·밝기 입력, 터치 부품 | 에뮬레이터에서 다섯 탭이 열리고 닫힘 |
| 2. Memo·Todo | 목록·편집·휴지통·실행 취소, 공유 받기 | UI 감사(§8.2) 통과 |
| 3. 알림 | Clock 알람, Day·Todo 리마인더, 부팅 복구, 알림 액션 | 도즈 상태 실기기에서 정시 울림 |
| 4. 동기화 | Memo 드라이브, Day 캘린더, (D7이면) Todo·Clock | MEMO-SYNC 불변식 시험을 모바일 경로로도 |
| 5. Day·Clock·Calc 화면, 위젯 | | UI 감사 |
| 6. 배포 | D5대로 | |

---

## 14. 열린 결정 (각각 추천)

| # | 결정 | 추천 | 이유 |
|---|---|---|---|
| **D1** | 기현님의 휴대폰 조작 방식(손가락·스타일러스를 입에·발·스위치 접근·음성·블루투스 키보드) | **먼저 알려 주세요.** 모르는 동안은 §8.1 바닥(한 번 탭, 48dp, 키보드 단축키)을 다 지킴 | 데스크톱 규칙 전부가 조작 방식에서 나왔다 |
| D2 | 가부 실측 ①이 실패하면 | Slint 유지 + Android 접근성 다리를 vendor 패치로 | UI 코드를 두 벌로 만들지 않는다. 다리가 너무 크면 그때 Compose |
| D3 | 탭 구성 | Memo · Todo · Day · Clock · Calc 다섯, 순서는 쓰는 빈도 | 아래 막대 5칸은 Android 권장 상한 |
| D4 | Calc를 탭에 넣나 | 넣음 | core가 있어 비용이 작고 `PROCESS_TEXT`가 쓸모 있다 |
| **D5** | 배포: 직접 APK(사이드로드) / Play 스토어 | **1차는 직접 APK(GitHub 릴리스)**, Play는 안정 뒤 | Play는 `USE_EXACT_ALARM` 심사·개발자 계정·정책 문서가 필요. 단, 서명 키가 OAuth Android 클라이언트(SHA-1)를 정하므로 **처음부터 릴리스 키 하나로 고정**하고 안전하게 보관(위치만 기록) |
| D6 | iOS 비용(Mac·Apple 계정) | Android가 쓸 만해진 뒤 결정 | 지금 쓸 Mac이 없으면 비용만 생김 |
| **D7** | Todo·Clock·Calc 동기화 | MEMO-SYNC 엔진을 일반화해 같은 `appDataFolder`에 종류별 항목 | 엔진·불변식 시험을 한 벌로. Memo 스레드와 맞춰야 함 |
| D8 | 동기화가 꺼진 사용자의 유실 방지 | 첫 실행 안내 + 메모 N개 넘으면 한 번 권함 + 내보내기 | 앱 삭제 = 데이터 삭제가 모바일 기본이다 |
| D9 | 앱 아이콘 | 남은 틴트 **grey** 바탕에 다섯 틴트 점 | 데스크톱 앱 색과 겹치지 않으면서 스위트임이 보임 |
| D10 | 렌더러 | 실측 ③에서 FemtoVG vs Skia 크기·속도를 재고 작은 쪽 | 데스크톱도 FemtoVG를 쟀다(+0.67MB) |
| D11 | 배경화면 비침(`windowShowWallpaper`) | 되면 켬, 설정에서 끌 수 있게 | 데스크톱의 진짜 투명과 같은 감, 비용 0 |
| D12 | 자동화 인텐트 권한 | 읽기·추가는 열고, 고치기는 "자동화 허용" 켜야, 지우기는 1차에 없음 | 에이전트 친화와 남의 앱의 오용 사이 |

---

## 15. 검토 기록

(검토 뒤 채움)
