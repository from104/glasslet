# Glasslet Clock 설계 검증 보고서 (Antigravity 검증)

- **검증 대상**: [CLOCK-DESIGN.md](CLOCK-DESIGN.md) (초안 2)
- **검증자**: Antigravity (웹 검색 + 코드베이스 교차 검증)
- **검증일**: 2026-11-29
- **비교 기준**: [SUITE-PLAN.md](SUITE-PLAN.md), [MEMO-DESIGN.md](MEMO-DESIGN.md), 현재 워크스페이스(`Slint 1.19.1`, `glasslet-shell`, `packaging/`), 및 최신 OS/Rust 크레이트 문서

전반적인 제품 방향(심플한 3탭 UX, 알림 허브 역할, `Clock` trait 주입 테스트, 핵심 외 기능 과감히 제거)은 잘 잡혀 있다. 다만 **프로세스 간 통신·`acks.json` 쓰기 충돌·GNOME 트레이 부재·Windows 토스트/절전/포커스 제약·Slint 1.19 내장 트레이 활용 여부** 등 구현 단계에서 막히거나 오동작할 **치명적 설계 결함 5건, 크레이트/OS API 함정 7건, 보안·동시성·누락 디테일 10건**을 확인했다.

---

## 1. 치명적 설계 결함 (구현 전 수정 필수)

### 1-1. 잠금 파일만으로 "기존 창 앞으로" 및 `--timer` 전달 불가
- **설계 내용**: `CLOCK-DESIGN.md` §2("두 번째 실행은 잠금 파일로 감지 → 기존 창을 앞으로"), §5("앱끼리 직접 통신하지 않고 파일로만 약속", `glasslet-clock --timer 25m --label "보고서 쓰기"`).
- **검증 결과**:
  1. **잠금 파일(`DirLock`)은 신호 전달 수단이 아니다.** 트레이에 숨어 있는 1차 프로세스에 "창을 표시하라"거나 "25분 타이머를 시작하라"는 명령을 전달할 수 없다. (`MEMO-DESIGN.md` §2에서도 IPC 소켓 전까지는 토스트만 띄우고 종료한다고 한계를 인정함.)
  2. 현재 공용 잠금 구현(`crates/glasslet-shell/src/paths.rs`)은 **Windows에서 `process_alive()`가 무조건 `true`를 반환**하는 스텁이다. Windows에서 비정상 종료 후 30초(`LOCK_STALE_AFTER`) 동안 죽은 프로세스를 살아 있다고 오판하며, 다른 앱·CLI의 상주 프로세스 생존 감지("Clock이 꺼져 있어 알림이 울리지 않습니다")에도 부적합하다.
- **권장 해법**:
  - **로컬 소켓 IPC 도입(추천)**: `interprocess` 크레이트의 `local_socket` (Linux Unix Domain Socket / Windows Named Pipe). 소켓 바인딩/연결 하나로 **① 단일 인스턴스 보장, ② 죽은 프로세스 즉시 감지(OS 커널이 핸들 회수), ③ 2차 실행 시 `show` 및 `--timer` 인자 전달, ④ 다른 앱/CLI의 Clock 실행 여부 확인**을 한 번에 해결.
  - 파일 기반만 고수할 경우: `clock-cmd.json` 같은 명령 드롭 파일을 감시하고, 프로세스 생존 감지는 `flock` / Windows `CreateMutexW`로 분리해야 함.

### 1-2. `acks.json` 단일 쓰기(Single-Writer) 원칙 모순 및 GC 누락
- **설계 내용**:
  - §5: `acks.json # Clock만 씀: 울림·끄기·다시 알림·완료 결과`
  - §5: `파일마다 쓰는 앱이 하나라서 쓰기 충돌이 없다.`
  - §5: `주인 앱이 읽고 자기 데이터에 반영(Todo는 완료 처리, Day는 "알림 확인됨" 표시) 후 항목을 지움.`
- **검증 결과**:
  1. **직접 모순**: 주인 앱(Day·Todo·Memo)이 `acks.json`에서 항목을 지우면 **4개 앱이 `acks.json`을 동시에 수정**하게 되어 단일 쓰기 원칙이 깨지고 갱신 유실(lost update)이 발생한다.
  2. "자기 데이터 파일(`todo.json` 등)에서 항목을 지운다"는 의도였다면, **`acks.json`의 항목을 언제 누가 청소(GC)하는지** 규칙이 없어 파일이 영원히 커진다.
  3. **재시작 중복 울림 버그**: Clock이 `day.json` 항목을 울린 뒤 Day가 아직 실행되지 않아 `day.json`에 항목이 남아 있는 상태에서 Clock이 재시작되면, `acks.json`을 교차 확인하지 않으면 "10분 이내 놓친 알람"으로 오인해 **또 울린다.**
  4. **스누즈 중 원본 변경/삭제**: Day 일정을 5분 스누즈한 사이 사용자가 Day에서 일정을 취소하거나 시간을 바꿨을 때, `state.json`의 스누즈가 원본 `(source, id, original_at)`과 대조되지 않으면 취소된 일정이 5분 뒤 그대로 울린다.
- **권장 해법**:
  - `acks.json`은 **오직 Clock만 쓰기**로 고정.
  - 주인 앱은 `acks.json`을 읽기만 하고 자기 `*.json`에서 처리 완료된 항목을 제거(또는 반복 일정이면 다음 `at`으로 교체).
  - Clock은 `reminders/*.json` 스캔 시 **원본에서 사라졌거나 `at`이 변경된 ID**를 `acks.json`에서 자동 정리(GC)하고, 스누즈도 `(source, id, original_at)` 기준으로 자동 취소.

### 1-3. 순정 GNOME에서 시스템 트레이 아이콘 부재 (유령 프로세스 위험)
- **설계 내용**: §2 "창을 닫아도 상주, 트레이 '종료'로만 끝남", 자동 시작 `--background`.
- **웹 검증 결과**:
  - **순정 GNOME(Fedora, Arch 등 — Ubuntu 제외)은 기본 패널에서 시스템 트레이(StatusNotifierItem)를 지원하지 않는다.**
  - `AppIndicator and KStatusNotifierItem Support` 확장이 없으면 `ksni`든 `tray-icon`이든 D-Bus 등록이 무시되어 **트레이 아이콘이 화면에 전혀 나타나지 않는다.**
  - 사용자가 창을 닫거나 `--background`로 부팅되면 창을 다시 띄울 수도, 종료할 수도 없는 유령 상태가 된다.
- **권장 해법**:
  1. Linux 시작 시 D-Bus `org.kde.StatusNotifierWatcher`의 존재 및 `IsStatusNotifierHostRegistered` 프로퍼티를 확인.
  2. 트레이 호스트가 없으면: `--background`여도 최소화 상태로 두거나 안내 토스트 표시, 창 메뉴(`≡`)에 **"완전 종료"** 항목 노출, 그리고 **1-1의 2차 실행 → 창 앞으로 IPC**를 필수 안전망으로 보장.

### 1-4. Windows `notify-rust`의 무음 드롭 및 액션 버튼 한계
- **설계 내용**: §3 "시스템 알림도 함께(freedesktop / Windows 토스트)", §9 `notify-rust`.
- **웹 검증 결과**:
  1. **AUMID 미등록 시 무음 드롭**: Windows에서 unpackaged `.exe`가 등록되지 않은 임의의 `app_id`로 토스트를 보내면 **에러 없이 알림이 조용히 무시**된다.
     - 해결하려면 NSIS/WiX 설치기가 시작 메뉴 `.lnk` 바로가기에 COM `IPropertyStore`로 `System.AppUserModel.ID`를 넣거나, 앱 첫 실행 시 `HKCU\Software\Classes\AppUserModelId\<AUMID>` 레지스트리 키를 등록해야 한다.
  2. **액션 버튼 불가**: `notify-rust`의 Windows 백엔드(`winrt-notification` 계열)는 Linux D-Bus와 달리 **토스트 내 버튼(`다시 알림` / `끄기` / `완료`) 콜백을 기본 지원하지 않는다.** (unpackaged 앱에서 버튼 콜백을 받으려면 COM `INotificationActivationCallback` 서버 등록 또는 `activationType="protocol"` 커스텀 URI 스킴 등록이 필요.)
  3. **방해 금지(Focus Assist)**: Windows 집중 지원/전체화면 게임 중에는 토스트 배너가 억제된다. (울림 창을 주 수단으로 둔 설계는 맞지만, 화면 잠금 시 "알림 + 소리만" 경로에서 집중 지원과의 상호작용을 인지해야 함.)

### 1-5. OS 포커스 탈취 방지와 울림 창 `Enter`/`Esc` 오작동 충돌
- **설계 내용**: §3 "울림 창 … 항상 위 … 키: `Enter` = 끄기, `S`·`Esc` = 다시 알림."
- **웹 검증 결과**:
  1. **포커스를 못 받는 경우**: Windows는 백그라운드 프로세스의 `SetForegroundWindow`를 차단하고 작업표시줄만 깜빡인다(`ForegroundLockTimeout`). Linux(GNOME Mutter / KWin)도 포커스 탈취 방지 때문에 새 창에 키보드 포커스를 주지 않는 경우가 많아 `Enter`/`S`/`Esc`가 안 먹는다.
  2. **포커스를 뺏는 경우의 더 큰 위험**: 반대로 울림 창이 강제로 포커스를 가져가면, 다른 앱에서 타이핑하던 사용자가 **마침 `Enter`를 누르는 순간 알람을 보지도 못하고 꺼버리는 치명적 UX 사고**가 발생한다.
- **권장 해법**:
  - 울림 창은 **`SWP_NOACTIVATE` + `HWND_TOPMOST`**(포커스 비탈취 항상 위)로 띄우거나,
  - 포커스를 얻더라도 **울림 창 표시 후 최초 500~800ms 동안 키보드 단축키(`Enter`/`S`/`Esc`) 입력을 무시하는 유예 가드**를 반드시 넣어야 한다.

---

## 2. 크레이트 및 OS API 검증 결과

### 2-1. 트레이: `tray-icon`보다 Slint 1.19 내장 `SystemTrayIcon`이 유리
- **설계 후보**: `tray-icon` (§9).
- **웹 + 코드베이스 검증**:
  - `tray-icon`의 Linux 기본 feature(`appindicator`)는 **GTK3 + `libayatana-appindicator3-dev` C 라이브러리와 GTK 메인 루프**를 요구해 Slint/winit 메인 루프와 충돌한다. (`tray-icon`을 쓴다면 반드시 `default-features = false, features = ["ksni"]`로 전환해야 함.)
  - **중요 발견**: 현재 워크스페이스의 **Slint `1.19.1`**(`Cargo.lock`)에는 **Slint 1.17부터 `SystemTrayIcon` 컴포넌트가 기본 내장**되어 있다(`system-tray` Cargo feature — Linux/BSD는 순수 Rust `ksni`, Windows/macOS는 네이티브 트레이 사용).
  - 장점: 별도 이벤트 루프 브릿지 불필요, `SystemTrayIcon`이 표시 중이면 Slint 이벤트 루프가 자동 유지됨(또는 `slint::run_event_loop_until_quit()` 사용), 추가 GTK C 의존성 없음.
  - 또한 `i-slint-backend-winit 1.19.1`이 **이미 `zbus`를 `Cargo.lock`에 포함**하고 있으므로, Linux D-Bus(`logind`, `notify-rust`, `ksni`)가 `zbus`를 공유해 바이너리 크기 증가를 최소화할 수 있다.

### 2-2. 시간·시간대: `jiff` 확정 추천, 단 DST Gap 정의와 런타임 TZ 갱신 주의
- **설계 후보**: `jiff` 또는 `chrono`+`chrono-tz` (§9).
- **웹 검증**:
  - **`jiff`가 확실히 우세**:
    - Linux/macOS: 시스템 `/usr/share/zoneinfo`를 동적으로 읽어 **바이너리 크기 증가 최소화** + OS `tzdata` 업데이트 자동 반영(`chrono-tz`는 리눅스에도 전체 TZDB를 정적 내장).
    - Windows: 기본 `tzdb-bundle-platform`으로 `jiff-tzdb` 자동 내장 + `GetDynamicTimeZoneInformation` → CLDR 매핑 내장으로 **별도 크레이트 없이 IANA ID 자동 인식**.
  - **DST Gap(없는 시각) 해석 불일치 주의**(§4):
    - 설계: `"없는 시각은 다음 유효 시각, 두 번 있는 시각은 첫 번째만."`
    - `jiff::tz::Disambiguation::Compatible`(RFC 5545 표준)은 02:00→03:00 점프 시 `02:30`을 **`03:00`(전환 직후)이 아니라 `03:30`(+1시간 이동)**으로 계산한다. `03:00`을 원하는지 `03:30`을 원하는지 명시하고 테스트로 고정해야 한다.
  - **상주 중 시스템 시간대 변경 함정**: `jiff::tz::TimeZone`은 불변이며 내부 캐시를 유지한다. OS 시간대가 바뀌면(Windows `WM_TIMECHANGE`, Linux `/etc/localtime` 변경) **`jiff::tz::db().reset()` 호출 후 `TimeZone::system()`을 다시 조회**해야 반영된다.
  - Windows의 `jiff-tzdb`는 정적 번들이므로, 향후 각국 DST 규칙 변경 시 앱 재빌드/업데이트가 필요하다.

### 2-3. 절전 복귀·벽시계 점프 감지: Windows Modern Standby(S0ix) 함정
- **설계 내용**: §4 "최대 30초마다 깨어 벽시계를 다시 읽음 + 절전 복귀 이벤트(logind / `WM_POWERBROADCAST`) 즉시 재계산 → 정확도 ±1초."
- **웹 검증**:
  1. **Windows Modern Standby (S0ix)**: 최신 Windows 11 노트북(S0 Low Power Idle)에서는 일반 창에 `WM_POWERBROADCAST`가 자동으로 오지 않는다. 반드시 **`RegisterSuspendResumeNotification`** (또는 창 없이 동작하는 **`PowerRegisterSuspendResumeNotification(..., DEVICE_NOTIFY_CALLBACK)`**)을 등록해야 한다.
  2. **`HWND_MESSAGE` 주의**: 숨김 백그라운드 앱에서 흔히 쓰는 메시지 전용 창(`HWND_MESSAGE`)은 브로드캐스트 메시지인 `WM_POWERBROADCAST`를 수신하지 못한다. **`DEVICE_NOTIFY_CALLBACK` 방식**을 쓰면 창 생성 여부와 무관하게 S3/S0ix 모두 안정적으로 수신한다.
  3. **`PBT_APMRESUMEAUTOMATIC` 필수**: 무인/자동 깨움에서는 `PBT_APMRESUMESUSPEND`가 오지 않으므로 `PBT_APMRESUMEAUTOMATIC`을 처리해야 한다.
  4. **Linux `timerfd` 보완**: `logind` `PrepareForSleep(false)`와 함께 Linux `timerfd_create(CLOCK_REALTIME, ...)` + **`TFD_TIMER_CANCEL_ON_SET`**을 쓰면 NTP 스텝이나 수동 시계 변경 시 `ECANCELED`로 **폴링 없이 즉시** 감지한다.
  5. **정확도 ±1초 조건**: 대기 시간은 고정 30초가 아니라 **`min(다음_알람까지_남은_시간, 30초)`**로 계산해야 ±1초 정확도가 성립한다.

### 2-4. 오디오(`rodio`): 유휴 CPU/전력 누수 및 2~5MB 바이너리 비대화 함정
- **설계 내용**: §1 "상주 시 CPU 거의 0", §3 "내장 3종", §9 `rodio`.
- **웹 검증**:
  1. **유휴 `OutputStream` 유지 금지**: `rodio::OutputStream`을 상주 내내 열어두면 CPAL/ALSA/PipeWire가 **계속 무음 버퍼 콜백을 돌려** 오디오 서버 절전(suspend)을 방해하고 CPU를 주기적으로 깨운다. 또한 블루투스 이어폰 연결/해제 시 출력 장치가 꼬여 소리가 나지 않는다. → **알람이 울릴 때만 `OutputStream`을 열고, 정지 즉시 `drop`**해야 한다.
  2. **바이너리 크기 함정**: `rodio` 기본 features는 Symphonia 전체 디코더(MP3/AAC/FLAC/Vorbis/WAV)와 `rand`를 끌어와 릴리스 바이너리가 **2~5MB 커진다.** 내장 소리 3종뿐이라면 **`default-features = false, features = ["playback"]` + 커스텀 `Source` 합성(벨/차임/비프)** 또는 단일 경량 WAV 디코더만 쓰면 크기를 크게 줄일 수 있다.
  3. **Linux 의존성 증가**: CPAL/ALSA 빌드에 `libasound2-dev`가 필요하며(현재 `DEVELOP-ko.md` 및 CI에 없음), Flatpak/Snap 패키징에 오디오 권한(`--socket=pulseaudio` / `audio-playback`) 추가가 필요하다.

### 2-5. 상주 메모리 `< 30MB` 목표와 Slint FemtoVG(OpenGL) RSS 현실성
- **설계 내용**: §1 "시작 < 200ms, 상주 시 CPU 거의 0, 메모리 < 30MB 목표."
- **웹 검증**:
  - Glasslet은 투명 창 알파를 위해 FemtoVG(OpenGL)를 사용한다(`CLAUDE.md`).
  - OpenGL/Mesa 드라이버를 초기화해 창을 띄운 뒤 `window.hide()`만 호출하면 GPU 컨텍스트·텍스처·드라이버 메모리가 즉시 반환되지 않아 **RSS가 40~80MB+에 머무는 경우가 흔하다.**
- **권장 해법**:
  - `--background` 자동 시작 시에는 **Slint 창을 생성하지 않고(Lazy Creation)** 트레이 + 알림 엔진만 구동해 시작 시간과 초기 RSS를 최소화.
  - 창을 닫을 때 단순 `hide()`로 30MB 이하가 나오는지 Linux(Mesa)/Windows에서 실측하고, 초과하면 창 인스턴스를 파괴했다가 트레이 클릭 시 재생성하는 방식을 검토해야 한다.

### 2-6. 2차 계획 "OS 예약 백업(절전 깨우기)"의 권한 장벽
- **설계 내용**: §2 "OS 예약 백업(systemd 사용자 타이머 / 작업 스케줄러, 앱이 꺼졌거나 절전 중에도 울림)은 2차."
- **웹 검증**:
  - **Linux**: `systemd.timer`의 `WakeSystem=true`는 **`CAP_WAKE_ALARM` 커널 권한**이 필요해 **일반 `systemd --user` 타이머에서는 작동하지 않는다.** (PC가 켜져 있고 앱만 꺼진 상태에서 실행시키는 용도는 가능하지만, "절전 깨우기"는 root/시스템 타이머 없이는 불가.)
  - **Windows**: 작업 스케줄러의 `WakeToRun`은 전원 관리 옵션("절전 모드 해제 타이머 허용")에 의존하며, **Modern Standby(S0ix) 노트북**에서는 SoC 전력 정책에 따라 안정적으로 깨우지 못하는 경우가 많다.
- **권장 조치**: 2차 목표를 **"앱이 꺼졌을 때 자동 실행(PC 켜짐 상태)"**과 **"절전 깨우기(권한/하드웨어 제약 있음)"**로 분리해 기대치를 현실화해야 한다.

### 2-7. Flatpak / Snap 샌드박스와의 구조적 충돌
- **설계 내용**: §2 `~/.config/autostart`, §5 공유 `~/.local/share/glasslet/reminders/`, §5 `glasslet-day --open …` 직접 실행.
- **웹 + 코드베이스 검증**(`packaging/flatpak/io.github.from104.glasslet.calc.yml`, `packaging/snap/snapcraft.yaml`):
  - 앱마다 별도 Flatpak으로 배포하면 **3가지가 모두 차단**된다:
    1. `$XDG_DATA_HOME`이 앱별 `~/.var/app/<id>/data`로 격리되어 `reminders/` 공유 불가.
    2. 샌드박스 안에서 다른 앱 바이너리(`glasslet-day`)를 `Command::new`로 직접 실행 불가(`org.freedesktop.portal.OpenURI` + 커스텀 URI 스킴 필요).
    3. `~/.config/autostart` 직접 쓰기 불가(`org.freedesktop.portal.Background` / `ashpd` 크레이트 필요).
  - Snap(`confinement: strict`)에서도 앱 간 숨김 디렉터리 공유와 크로스 앱 실행에 동일 제약이 있다.
- **권장 조치**: Flatpak/Snap은 **Glasslet Suite 통합 패키지 1개**로 묶거나(가장 깔끔), 앱별 Flatpak/Snap에서는 연동이 제한됨을 설계 문서에 명시하고 URI/포털 전략을 정해야 한다.

---

## 3. 보안 · 동시성 · 누락 디테일 · 코드베이스 정합성

| 영역 | 발견된 문제 / 누락 | 권장 수정 |
|---|---|---|
| **`open` 명령 보안 & Memo 호환** (§5) | ① `id`가 `-`로 시작하면 옵션 인젝션 위험.<br>② `MEMO-DESIGN.md` §4에서 Memo ID는 ULID가 아니라 **상대 경로(`업무/회의.md`)**.<br>③ Windows/AppImage/로컬 빌드에서 형제 바이너리가 `$PATH`에 없을 수 있음. | 실행파일 화이트리스트(`glasslet-day`, `glasslet-todo`, `glasslet-memo`) + `--open` `--` `<id>` 형식 강제 + `..`/절대경로/제어문자 거부 + `current_exe()` 형제 경로 우선 탐색 후 `PATH` 폴백. |
| **`notify` 파일 감시** (§5) | 원자적 저장(`write_atomic` = 임시파일 → `rename`)은 Linux `inotify`에서 **개별 파일 감시를 끊어먹음**. | 반드시 **`reminders/` 디렉터리 전체를 감시**하고 `notify-debouncer-full`(또는 50~150ms 디바운스)로 `Create`/`Modify(Name)` 처리. |
| **경로 & 테스트 격리** (`paths.rs`) | 현재 `GLASSLET_CONFIG_DIR`만 있고 `data_root()` / `GLASSLET_DATA_DIR`이 없음. Windows에서 `settings.json`(기계별)과 `state.json`/`lock`(로컬 런타임)이 모두 Roaming `%APPDATA%`에 섞임. | `glasslet-shell::paths`에 `data_root()`(`GLASSLET_DATA_DIR`, 미지정 시 테스트용 `GLASSLET_CONFIG_DIR` 연동 여부 명시) 추가. Windows `lock`/`state.json`은 `%LOCALAPPDATA%` 분리 권장. |
| **다중 PC 동기화 `acks.json` 충돌** (§3) | Syncthing/Dropbox로 `reminders/`를 동기화하면 두 PC의 Clock이 모두 `acks.json`을 써서 충돌 사본 생성 가능. | `"이 PC에서 알람 울림"`이 꺼진 PC는 `acks.json` 쓰기 금지(읽기 전용), 또는 호스트별 파일(`acks.<machine>.json`) 검토. |
| **세계 시계 도시 DB 누락** (§3) | `jiff`/`chrono-tz`는 IANA ID(`Asia/Seoul`)만 제공하며 한글 도시명("샌프란시스코", "오사카", "런던")이나 초성 매핑이 없음. | 100~300개 주요 도시의 영문·한글·국가·IANA ID 내장 TSV 테이블(Calc의 `names.tsv` 방식) 설계에 추가 필요. |
| **스톱워치 일시정지 & 벽시계 점프** (§4) | "시작 시각만 저장"하면 **일시정지(pause)** 상태와 실행 중 NTP/시간대 변경 시 경과 시간이 어긋남. | 실행 중에는 단조 시계(`Instant` / `CLOCK_BOOTTIME`)로 경과 측정, 저장은 `{ accumulated_ms, running_started_epoch_ms }` 구조 사용. |
| **동시 울림 처리 누락** (§3) | 같은 시각에 알람 2개(예: 오전 9시 Todo 마감 + Day 일정)가 동시에 울릴 때 UI 동작이 미정. | 울림 창은 1개 유지 + 내부에 동시 울림 큐/목록 표시("외 1건") 및 "모두 끄기" 또는 순차 처리 규칙 정의. |
| **Slint `Path` 링 & `live_resize`** (`window.rs`) | ① Slint `Path` `ArcTo`는 `progress == 1.0`에서 시작=끝이 되어 원이 붕괴 → `0.99999turn` 클램핑 또는 반원 2개 분할 필요.<br>② `glasslet-shell::window::live_resize`가 `thread_local` 단일 창만 지원(다중 창 시 주의). | 글래스 링 컴포넌트에 클램핑/분할 반영. 울림 창은 크기 조절 비활성화 또는 `live_resize` 다중 HWND 맵으로 확장. |
| **접근성(젓가락 입력) & 폰트 라이선스** (`CLAUDE.md`, `ROADMAP.md`) | ① 프리셋 칩 "길게 눌러 바꿈"(§3)의 키보드 대체 수단 누락.<br>② 메인 3탭 단일키 단축키 표 누락, `Ctrl+Z` 외 단일키 Undo 없음.<br>③ Calc 숫자 폰트 `Digital-7 Mono`는 개인용 프리웨어. | 탭(`1` `2` `3` / `←` `→`), 추가(`+`), 타이머(`Space`/`l`/`r`), 프리셋 편집 키보드 경로, 단일키 Undo(`u` 등) 추가. 배포 전 오픈 라이선스 숫자 폰트 검토. |
| **화면 잠금 감지 폴백** (§3) | Linux에서 `logind` `LockedHint`가 일부 DE/화면보호기에서 갱신되지 않는 경우 존재. | Linux: `logind` `LockedHint` + `org.freedesktop.ScreenSaver.GetActive` 병행 확인. Windows: `WTSRegisterSessionNotification` (`WTS_SESSION_LOCK`/`UNLOCK`). |

---

## 4. 잘 설계된 부분 & 검증 기반 권장 스택

### 잘 설계된 부분 (유지 추천)
- **알림 허브 아키텍처**: 각 앱이 자기 파일(`day.json`, `todo.json`, `memo.json`)의 소유권을 갖고 Clock이 통합 스케줄링하는 구조는 결합도가 낮아 매우 우수함(`acks.json` 단일 쓰기 + GC만 보완하면 완성도 높음).
- **스위트 개발 순서 제안**: Clock을 Day·Todo보다 먼저 만드는 제안(§5)은 알림 허브 계약(`glasslet-shell::reminders`)을 선제 고정할 수 있어 타당함.
- **`Clock` trait 주입 테스트 & 깨진 JSON 보존(`*.bad-날짜`)**: 결정론적 시간 테스트와 정보 유실 방지 원칙에 완벽히 부합.
- **과감한 범위 절제**: 1차에서 아날로그 시계·다중 타이머·포모도로·알람별 소리 설정을 뺀 결정이 "심플·직관" 원칙과 정확히 일치.

### 검증 기반 권장 크레이트 조합

| 역할 | 설계 후보 | 검증 후 권장안 | 이유 |
|---|---|---|---|
| 시간·시간대 | `jiff` or `chrono`+`chrono-tz` | **`jiff`** (`tzdb-bundle-platform` 기본) | Linux 바이너리 최소 + Windows IANA 자동 매핑 + DST 일급 지원 |
| 트레이 | `tray-icon` | **Slint 1.19 내장 `SystemTrayIcon`** (1순위) 또는 `tray-icon` (`default-features = false, features = ["ksni"]`) | GTK3/C 의존성·이벤트 루프 충돌 원천 회피 |
| 오디오 | `rodio` | **`rodio`** (`default-features = false, features = ["playback"]` + 코드 합성 또는 단일 WAV, **울릴 때만 `OutputStream` 생성/해제**) | 바이너리 2~5MB 절감 + 유휴 CPU 0 + BT 장치 변경 대응 |
| 알림 | `notify-rust` | **Linux: `notify-rust` (`zbus` 공유)** / **Windows: AUMID 등록(설치기 `.lnk` 또는 `HKCU`) + WinRT 토스트 주의** | Windows 무음 드롭 방지 (액션 버튼 필요 시 프로토콜/COM 활성화 설계) |
| 파일 감시 | `notify` | **`notify` + `notify-debouncer-full`** (디렉터리 감시) | 원자적 `rename` 대응 및 이벤트 폭주 방지 |
| 단일 인스턴스·IPC | 잠금 파일 | **`interprocess` (`local_socket`)** | 창 앞으로 띄우기, `--timer` 전달, Windows/Linux 생존 감지 통합 해결 |
| Linux D-Bus | (미지정) | **`zbus`** (이미 `Cargo.lock`에 포함) | `logind` `PrepareForSleep` / `LockedHint` / 트레이 호스트 감지를 추가 의존성 없이 구현 |
| Windows 절전 | `WM_POWERBROADCAST` | **`PowerRegisterSuspendResumeNotification`** (`DEVICE_NOTIFY_CALLBACK`) | Modern Standby(S0ix) 및 창 없는 `--background` 모드 모두 안정 동작 |
