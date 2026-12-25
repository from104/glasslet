# 모바일(Android) 앱 빌드 노하우

2026-12-04까지 Calc·Memo·Clock을 Android로 옮기며 알게 된 것. 다음 앱(Todo·Day)도 이 순서로 한다. 설계는 `MOBILE-DESIGN.md`, 앱별 기능표는 `MOBILE-CALC.md`·`MOBILE-MEMO.md`·`MOBILE-CLOCK.md`.

## 1. 큰 방침: 휴대폰 판은 데스크톱 앱 그 자체

- 휴대폰 화면을 새로 짜지 않는다. **데스크톱 `main.rs`와 `ui/*.slint`를 그대로 Android용으로 빌드**하고, 다른 점만 한곳에 모은다.
  - `crates/<app>/src/platform.rs`: 데스크톱 쪽과 Android 쪽(`#[cfg(target_os = "android")]`). 창 호출, 클립보드, 내보내기, 밝기, 링크, TLS.
  - 뷰에는 `in property <bool> mobile;` 하나. 휴대폰에서만 다른 모양·동작은 이걸로 가른다. 데스크톱 동작은 바뀌면 안 된다.
- 크레이트 연결 두 방식:
  - Calc: `mobile/calc/rust/src/lib.rs`가 `#[path = ".../main.rs"] mod calc;` (main.rs에 `crate::` 경로가 없을 때).
  - Memo: `[lib] path = "../../../crates/glasslet-memo/src/main.rs"`로 **main.rs를 라이브러리 루트**로. `crate::` 경로와 하위 모듈이 그대로 산다. `android_main`은 main.rs 안에 cfg로 둔다. (권장)
- `.slint`: build.rs가 데스크톱의 `ui/app.slint`(또는 트레이를 뺀 작은 루트)를 컴파일. 라이브러리 경로 `@glasslet-ui`, 필요하면 `@memo-ui`·`@calc-ui`. Memo처럼 `@tr` 번역을 쓰면 build.rs에 같은 `.po` 생성(도메인 = 패키지 이름).
- 공용 층 `mobile/shared`
  - `rust/` (`glasslet-mobile-shell`): `init`(경로·언어 환경 변수, 한 번만), `finish`, `on_leave`, `hangul_font`, `java`, `look`, `desktop`(창 호출 대체).
  - `android/java/.../Helper.java`: 각 앱 Gradle이 `sourceSets.main.java.srcDirs`로 포함.
  - 앱 크레이트에 복사본을 만들지 않는다.

## 2. 도구와 빌드

| 항목 | 값 | 이유 |
|---|---|---|
| NDK | **r30** (`~/Android/Sdk/ndk/30.0.16248370`) | r29는 Skia 미리 빌드본이 쓰는 `std::__ndk1::__hash_memory`가 없어 `dlopen` 실패 |
| JDK | **21** (`/usr/lib/jvm/java-21-openjdk-amd64`) | 기본 JDK 25는 Slint Java 도우미(Java 8 소스)를 못 받음 |
| `ANDROID_JAR` | `platforms/android-36/android.jar` | Slint Java 도우미가 API 33 클래스(`OnBackInvokedCallback`) 사용 |
| `ANDROID_BUILD_TOOLS_VERSION` | `36.0.0` | 정하지 않으면 Slint 백엔드 빌드가 하나를 고르고 경고를 냄 |
| 빌드 | `cargo ndk -t arm64-v8a -t x86_64 -P 30 -o …/jniLibs build --release` → Gradle(AGP 9.2.0, Gradle 9.4.1, `android.builtInKotlin=false`) | 각 앱 `build.sh` |
| minSdk / target | 30 / 36 | D13 |
| 패키징 | `useLegacyPackaging true` | `.so` 압축: 내려받기 약 절반(8 MB대) |
| 렌더러 | Skia뿐 | Android 백엔드에 다른 선택지 없음 |
| TLS | rustls (`tls-rustls` 기능 전달) | Android 앱엔 OpenSSL 없음. 동기화 크레이트들은 `default-features = false` |

- 보낼 APK는 arm64만(x86_64 `jniLibs`를 잠깐 빼고 Gradle). 프로젝트 폴더 한도 20 MiB.
- 에뮬레이터: `emulator -avd qcalc35 -no-window -gpu swiftshader_indirect`. 시험 앱 `uiautomator dump`는 실행 직후 몇 초 느리다(탭 스크립트는 다시 시도).
- 다 쓰면 에뮬레이터를 PID로 끈다.

## 3. Slint: 업스트림 접근성 포크 + 우리 패치

- 1.19.1 Android 백엔드엔 **접근성이 없다**(TalkBack이 화면을 덩어리 하나로 봄). 업스트림 PR 묶음(slint-ui/slint #15055–#15059, fidderr 포크)을 **커밋 `4cffa749dc`로 고정**해서 쓴다(기현님 승인).
- `vendor/slint-android/`: 포크의 `i-slint-common/core/compiler`를 `cargo vendor`로 꺼내 붙인 패치(각 앱 Cargo `[patch."https://github.com/fidderr/slint"]`). 내부 경로 의존은 같은 폴더나 git으로 고쳐 둠.
  - 데스크톱과 같은 `StyledText` `byte-offset-at`·`raw_text()` (Memo).
  - 생성된 `show()`: 그 컴포넌트를 창의 컴포넌트로 다시 세움. **Android는 창 어댑터가 하나**라 마지막에 만든 창만 보였다.
  - 생성된 `hide()`: 화면에 있는 컴포넌트일 때만 창을 숨김.
  - `set_component`: 팝업을 먼저 닫고 초점을 제대로 뺌(옛 화면의 키보드·글자 손잡이가 남던 것), 어댑터에 알림, 접근성 트리를 새로 만듦(AccessKit 패닉), 키보드 자리를 비움.
  - `window::glasslet_on_deactivated(f)`: 앱이 화면을 떠날 때(홈·다른 앱·잠금) 부름 → 저장.
- 업스트림에 들어가면 이 폴더를 지운다.

## 4. Android에서 꼭 챙길 것 (겪은 순서)

1. **한글·기호 글꼴**: fontique는 fonts.xml의 `postScriptName`이 있는 항목으로만 문자별 대체를 만든다. 삼성 폰에선 한글이 □. `hangul_font::ensure()`가 `lang="ko"` 시스템 글꼴과 `*symbol*` 글꼴을 Hang·Kore·Zyyy·Zsym·**Latn**에 붙인다(기호는 둘레 글자의 문자 체계를 따른다: 한글 사이 ☐는 Hang). 붙일 때는 그 문자 체계의 시스템 목록(fonts.xml) 뒤에 둔다: fontique는 키가 비어 있을 때만 시스템에 물으므로 먼저 붙이면 시스템 목록이 가려진다. **UI 스레드마다 한 번**: Slint의 글꼴 모음은 스레드의 전역 문맥에 있고, 뒤로 나갔다 다시 열면 `android_main`이 새 스레드에서 돈다(프로세스당 `Once`였을 때 다시 연 화면에서 ▾·☐가 □). 글꼴 파일은 프로세스당 한 번 읽어 나눠 쓴다(다시 열 때마다 32 MB를 새로 읽으면 그만큼 메모리가 늘었다).
2. **창 하나**: 메모·목록·보드를 오가려면 위 `show()` 패치. `window().is_visible()`은 모든 창에서 같은 값이라 휴대폰에선 믿지 않는다(`platform::MOBILE`이면 늘 `show()`).
3. **뒤로 가기**: 처리 안 하면 액티비티가 끝난다.
   - 창마다 맨 바깥 `FocusScope`의 **`capture-key-pressed`**에서 `Key.Back`: 팝업 → 확인창 → 목록·입력 칸 → 페이지 순으로 닫고, 연 게 없을 때만 놓아준다.
   - 초점이 사라지면(서서히 나타나는 팝업에 `focus()`한 경우) 키가 아무 데도 안 가서 앱이 닫힌다. 휴대폰에선 팝업·확인창·메뉴가 초점을 가져가지 않게 하고(`keep-focus`, `if (!mobile) …focus()`), 입력 칸이 닫히면 창의 초점 범위로 되돌린다.
4. **여백**: targetSdk 35+는 edge-to-edge 강제. `safe-area-insets`와 `virtual-keyboard-position/size`로 내용 영역을 줄인다. 오버레이(팝업·알림)의 y와 `area-height`는 그 안쪽 기준으로.
   - 키보드: Calc 계산 화면은 **덮기**(단추 크기 유지, 기현님), 쓰는 화면(메모·기록 메모)은 **자리 내기**.
5. **터치**: hover가 없다. 기록 줄 메뉴 단추는 늘 보이게, 탭 = 열기, 길게 누르기(600 ms Timer) = 메뉴(데스크톱의 오른쪽 클릭). 터치는 `pointer-event`에 왼쪽 단추로 안 올 수 있어 `clicked`를 쓴다.
6. **좁은 화면**: 360 dp에서 머리 띠가 넘친다. 탭 폭을 남는 폭에서 나눠(32~48 dp) 메뉴·탭·기록·설정 단추를 모두 둔다(QCalc 배치, 기현님).
7. **저장**: Android는 말없이 프로세스를 죽인다. `on_leave`에서 저장, `run()` 끝에서도 저장. 키 입력 직후 홈→강제 종료로 시험한다.
8. **다시 들어오기**: 뒤로 나가도 프로세스는 남고 `android_main`이 다시 돈다. 정적 값·`Once`·스레드·잠금을 점검(단일 인스턴스 잠금은 휴대폰에서 끔, `finish()`로 옛 액티비티 참조를 지움).
9. **JNI**: `FindClass`는 앱 클래스를 못 본다 → 액티비티의 클래스 로더로 `Helper`를 읽는다. 호출마다 로컬 프레임, 예외는 지운다. Java 쪽 `runOnUiThread` 안은 try/catch(UI 스레드 예외는 앱 종료). 공유는 `EXTRA_TEXT` 20만 자까지(Binder 한도), 넘으면 실패로 알린다.
10. **밝기**: `Palette`(std-widgets)는 데스크톱 크기에 0.5 MB라 안 쓴다. 휴대폰 다크 여부는 Java로 1초마다 묻는다(네이티브 설정은 실행 중 안 바뀜). 앱 밝기가 바뀌면 상태바·네비바 아이콘 색을 `WindowInsetsController`로 맞춘다. 밝기 적용은 `invoke_from_event_loop`로 늦춘다(호출하는 쪽이 앱 상태를 빌리고 있을 수 있다).
11. **데스크톱 전용 기능 정리**: 창 이동·크기·항상 위·트레이·로그인 시작·데이터 폴더·모든 창 보이기/숨기기·투명도·Downloads 저장·업데이트 확인·종료 메뉴는 휴대폰에서 뺀다. 보드는 휴대폰에서 **들어갔다 나오는 하위 목록**. 다른 앱 알림(Memo 리마인더 등)은 Clock이 휴대폰에 들어온 뒤 연결할 일.
13. **`GLASSLET_CONFIG_DIR`은 진짜 폴더**: `init`이 앱 전용 폴더로 이 변수를 세우므로 `paths::is_scratch()`가 참이 된다. 시험용 동작(Clock은 소리 끔)을 거기에 걸어 둔 앱은 `!MOBILE &&`로 막는다.
14. **알람(Clock)**: 꺼진 앱은 아무것도 못 한다. 다음 울릴 시각(알람 1주치·타이머·다시 알림)을 바뀔 때만 `AlarmManager.setAlarmClock`에 넘기고(`Alarms.java`), 그 시각에 `AlarmReceiver`가 알람 알림(알람 볼륨·되풀이 소리·전체 화면 인텐트·10분 제한)을 띄워 앱을 부른다. 앱이 울리기 시작하면 알림을 조용히 하거나 지운다. 재부팅·업데이트 뒤엔 `BootReceiver`가 다시 건다. 잠금 화면 위 표시(`setShowWhenLocked`)는 울리는 동안만. 권한: `USE_EXACT_ALARM`, `POST_NOTIFICATIONS`(첫 실행에 묻기), `USE_FULL_SCREEN_INTENT`, `RECEIVE_BOOT_COMPLETED`. `canScheduleExactAlarms`는 API 31부터(minSdk 30).
15. **소리**: 외부 플레이어가 없다. 만든 WAV를 Java `MediaPlayer`(`USAGE_ALARM`, 반복, 3초마다 조금씩 크게)로 튼다.
16. **속성 이름이 enum을 가린다(포크)**: 컴포넌트에 `property <length> button`이 있으면 `accessible-role: button`이 그 길이로 풀려 컴파일이 깨진다(date.slint, 15ac1cd). 속성 이름을 enum 값과 겹치지 않게 짓는다.
17. **앱이 거는 알림(Todo·Day)**: `mobile/shared`의 `Reminders.java`·`ReminderReceiver`·`ReminderOpen`, Rust는 `glasslet_mobile_shell::reminders::{schedule, take_events}`. 목록은 SharedPreferences(`glasslet_reminders`, 키 `g:<그룹>`)에 두고 `BootReceiver`가 재부팅·업데이트 뒤 다시 건다.
    - 알림을 누르면 리시버에서 액티비티를 바로 못 연다(Android 12+ 트램펄린 금지). 그래서 `ReminderOpen`(보이지 않는 액티비티)을 거친다. `singleTask`인 NativeActivity는 오래된 인텐트를 다시 받을 수 있어서, 누름·"완료"는 인텐트가 아니라 **`filesDir/glasslet-reminder-events` 파일**(`그룹\t종류\t내용` 한 줄씩)로 넘긴다. Rust가 이름을 바꿔 읽고 지운다.
    - `SCHEDULE_EXACT_ALARM`은 Android 14부터 **기본 거부**다. 그때는 `setAndAllowWhileIdle`로 떨어지고 에뮬레이터에서 1분 반쯤 늦었다(창이 최대 몇 분). 시험할 때 정확히 맞추려면 `appops set <패키지> SCHEDULE_EXACT_ALARM allow`.
    - 같은 목록이면 다시 넘기지 않는다(요약값 비교). 시험 중 다시 걸려면 알림을 껐다 켠다.
18. **`am force-stop`은 알람을 지운다**: 앱이 죽은 뒤 알림을 시험할 땐 `am kill`(홈으로 보낸 뒤)을 쓴다. `pm grant <패키지> android.permission.POST_NOTIFICATIONS`로 권한 대화상자를 건너뛴다.
19. **Back으로 나간 뒤 다시 열면** NativeActivity가 새로 만들어져 3~5초 검은 화면이 보인다(Todo, 에뮬레이터에서 봄). 홈으로 나갔다 오면 바로 뜬다.
12. **휴대폰 전용(QCalc 앱판)**: 진동 모드(설정, 복사·붙여넣기), 세로 고정(600 dp 미만), 공유 창으로 내보내기.
13. **휴대폰 배치와 넓은 창(기현님 규칙, 2026-12-07)**: 휴대폰은 세로 고정, 폭이 600 dp 이상인 창(태블릿, 펼친 폴더블, 넓은 분할 창)은 데스크톱 UI를 터치에 맞춰 보여 준다. 뷰에 속성을 둘로 나눈다. `touch`(Android면 늘 참: 뒤로, 여백, 손가락 크기, 길게 누르기, 창 단추·끌기 없음)와 `mobile`(= `touch && width < 600px`, 휴대폰 배치). 레이아웃 조건은 `mobile`로, 플랫폼 동작은 `touch`로 쓴다. 그러면 데스크톱 배치를 고치는 일이 태블릿에도 그대로 나온다. Rust가 배치를 알아야 하면 상수 `MOBILE`이 아니라 `platform::phone()`을 쓰고, `changed mobile`에서 콜백으로 받아 뷰를 다시 그린다(처음 값은 `changed`가 안 부르니 시작할 때 한 번 맞춘다). 세로 고정(`Helper.portraitOnPhones`)은 창이 아닌 화면 전체의 짧은 변으로 재고 설정이 바뀔 때마다 다시 잰다. 다섯 앱의 매니페스트 `configChanges`는 같은 목록을 쓴다. `smallestScreenSize`가 빠지면 폴더블을 접거나 펼 때 액티비티가 다시 만들어져 열린 화면이 닫힌다. 시험: 켜진 채 `adb shell wm size 1800x2200` ↔ `900x2000` ↔ `reset`(밀도는 그대로 두기: `wm density`를 바꾸면 Slint가 새 밀도를 안 받는다). Day·Todo가 이렇게 되어 있다.

## 5. 서명과 비밀

- 모든 앱 **같은 릴리스 키**: QCalc의 `~/Android/my-release-key.jks`(D14). 인증서 SHA-256 `9b410d72…d7b70a`.
- `mobile/<app>/build.sh`: `~/work/qcalc/.env`에서 `MY_JKS_*` **네 줄만** 읽어 환경으로(값 출력 금지, `set +x`), Gradle은 `--no-daemon`(데몬이 비밀을 쥐고 남지 않게). 네 값이 없으면 릴리스 빌드가 **멈춘다**(`GLASSLET_DEBUG_SIGN=1`일 때만 디버그 키).
- 디버그 키 앱 → 릴리스 키 앱은 덮어 깔 수 없다(지우면 데이터도 지워짐). **실제 데이터가 쌓이는 앱은 첫 판부터 릴리스 키.** Calc는 아직 디버그 키(바꿀 때 한 번 지워야 함).
- 빌드 뒤 `apksigner verify --print-certs`로 인증서 확인.

## 6. 검증 순서

1. 데스크톱: `cargo test`, `cargo clippy`(경고 0, DEVELOP.md「경고」), 헤드리스 sway 화면.
2. 에뮬레이터: 뒤로 가기(팝업·페이지·입력 칸·빈 화면), 다시 들어오기, 다크 전환, 좁은 화면(`wm density 480/450`), 홈→강제 종료 저장, 접근성 켠 채 화면 전환(`uiautomator dump`).
3. 실기기(A35): 한글 조합(삼성 키보드), 글꼴, TalkBack, 진동, 세로 고정.
4. agy 감사(`agy -p … --mode plan --add-dir <diff 폴더>`, 명령 권한이 없으니 diff를 파일로 넘김).
