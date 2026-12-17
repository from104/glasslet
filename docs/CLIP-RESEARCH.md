# Glasslet Clip 기술 조사

> 만들지 않기로 함(기현님, 2026-12-17). 시스템을 너무 많이 건드리고 더 나은 클립보드 앱이 이미 많다. 아래는 기록으로 남긴 조사다.

클립보드 관리기 `glasslet-clip`을 Linux, Windows, Android에서 만들 때 쓸 수 있는 기술과 제약을 정리한다. 조사일 2026-12-13. Antigravity(agy)의 교차 검증 결과를 반영했다(10장). 출처는 끝에 둔다. 앱 착수는 0.5.x로 정했다(기현님, 2026-12-13). 0.4.x 동안은 착수하지 않는다. "미확인"은 문서나 보고만 보고 직접 돌려 보지 않은 항목이다.

## 1. 요약

| 플랫폼 | 감시 방법 | 막히는 곳 | 권장 |
|---|---|---|---|
| Linux KDE Wayland | `ext-data-control-v1` (Plasma 6.4부터, `wlr`판은 6.5에서 제거) | Flatpak 샌드박스 안에서 전역 노출 여부 미확인 | 데몬이 data-control로 직접 감시 |
| Linux GNOME Wayland | Mutter에 data-control 없음 (이슈 #524, #1602 미해결) | 포커스 없는 클라이언트는 변화를 못 받음 | GNOME Shell 확장이 D-Bus로 데몬에 전달 |
| Linux X11 (KDE, 구형 GNOME) | XFixes `SelectSelectionInput` | GNOME 49는 X11 세션 기본 비활성, 50은 제거 | 데몬이 XFixes로 감시 |
| Windows 10/11 | `AddClipboardFormatListener` → `WM_CLIPBOARDUPDATE` | 없음 | 숨은 메시지 창 하나로 감시 |
| Android 10+ | 백그라운드 읽기 불가 (기본 IME와 포커스 앱만) | 상시 감시 불가 | 앱 포커스 시 읽기, 공유, 텍스트 선택 메뉴, 빠른 설정 타일 |

공통 원칙
- 감시와 보관은 상주 데몬(트레이)이 맡고, 창은 목록과 선택만 보여 준다. 로직은 `glasslet-clip-core`에 둔다(UI 의존 없음, 단위 테스트).
- 비밀 표지가 붙은 항목은 저장하지 않는다(5장).
- 기록은 로컬에 암호화해서 두고, Drive 동기화는 선택 사항으로 한다(6장).

## 2. Linux

### 2.1 Wayland 프로토콜
- `wlr-data-control-unstable-v1`: wlroots에서 시작해 대부분의 컴포지터가 채택했다. 지금은 deprecated 표시가 붙었고 후속으로 `ext-data-control-v1`을 권한다.
- `ext-data-control-v1`: wayland-protocols 표준판. wlr판을 그대로 옮긴 것이라 의미가 같다. 권한 있는 클라이언트가 현재 selection을 읽고 바꿀 수 있다. primary selection은 컴포지터가 지원할 때만 된다.
- 클라이언트는 `ext`를 먼저 찾고 없으면 `wlr`로 내려간다(Vim, wl-clipboard-rs가 이 순서).

### 2.2 KDE (KWin)
- Plasma 6.4.0(2025-06)에서 KWin이 `ext-data-control`로 옮기고 `wlr-data-control`을 같은 구현으로 함께 제공했다. Plasma 6.5.0(2025-10)에서 `wlr-data-control`을 뺐다(변경 기록 "Drop wlr-data-control support overlay"). 6.5 베타에서 CopyQ가 깨진 사례(bug 510176)는 `wlr`만 찾던 클라이언트 쪽 문제다. Clip은 `ext`를 먼저 찾아야 KDE 6.5 이상에서 동작한다.
- Plasma 6.5에서 `wl-paste --watch`와 wl-clipboard-rs의 `wl-copy`가 깨진 보고가 있었다(bug 511511, 513822). 버전별 회귀 검사가 필요하다.
- Klipper는 KGuiAddons의 `KSystemClipboard`로 data-control을 쓴다. 메인 스레드의 `QClipboard` 읽기와 data-control 소유권 변경이 겹쳐 교착이 난 사례(bug 509065)가 있어 별도 이벤트 큐와 스레드로 분리됐다. Clip도 Wayland 연결과 이벤트 큐를 UI 스레드와 분리한다. Qt의 `QClipboard::dataChanged`는 Wayland에서 창이 포커스를 가질 때만 온다. Slint Qt 백엔드의 클립보드로는 감시를 못 한다는 뜻이다.
- Klipper와 같이 돌면 서로의 selection 재설정이 충돌할 수 있다. Clip은 기본 동작에서 selection을 다시 소유하지 않는다(붙여넣을 때만 소유).

### 2.3 GNOME (Mutter)
- Mutter는 wlr/ext data-control을 지원하지 않는다. 지원 요청 이슈(#524)와 "포커스가 있을 때만 이벤트가 온다"는 이슈(#1602)가 열려 있다. `wl-paste --watch`도 Mutter에서 동작하지 않는다.
- GNOME의 클립보드 관리기는 전부 Shell 확장이다(Clipboard Indicator: Shell 46~50, Gnome Clipboard History, Recall 등). 확장은 Shell 내부의 `Meta.Selection` `owner-changed` 신호와 `St.Clipboard`로 내용을 얻는다.
- 권장: 50줄 안팎의 Shell 확장 `glasslet-clip@…`을 함께 배포한다. 확장은 selection 변화만 받아 세션 버스의 `io.github.from104.glasslet.Clip`으로 텍스트와 MIME 목록을 넘기고 붙여넣기 요청을 받아 `St.Clipboard.set_text`로 되돌린다. UI와 저장은 데몬이 한다.
  - Shell 버전마다 확장 메타데이터(`shell-version`)를 올려야 한다. GPaste가 GNOME 49에서 막힌 사례가 있다.
  - 확장 설치는 사용자가 한 번 켜야 한다. deb/rpm은 `/usr/share/gnome-shell/extensions/`에 넣을 수 있다. Flatpak 앱은 확장을 설치할 수 없으므로 앱이 안내만 한다.
- GNOME 49는 X11 세션을 기본으로 끄고(Mutter MR 4454) GNOME 50은 X11 세션 백엔드를 없앴다(MR 4505). XWayland 앱 실행만 남는다. GNOME에서 X11 경로는 구형 배포판용이다.
- Shell 확장은 GNOME 45부터 ES 모듈(`import St from 'gi://St'`)만 받는다. 큰 항목을 동기로 읽으면 셸이 멈출 수 있으므로 비동기 API를 쓴다.
- 대안: XWayland의 X11 클라이언트로 XFixes 감시. Mutter가 Wayland selection을 X11 쪽에 넘겨 주는 시점이 포커스에 묶이는지는 미확인. 우선순위 낮음.

### 2.4 X11
- `XFixesSelectSelectionInput`으로 `CLIPBOARD`(필요하면 `PRIMARY`)의 소유자 변경 이벤트를 받고, `ConvertSelection`으로 `TARGETS`와 내용을 읽는다. 큰 내용은 INCR로 온다.
- 소유 창의 `_NET_WM_PID`로 출처 앱을 알 수 있다(제외 목록에 쓸 수 있음). Wayland data-control에는 출처 앱 정보가 없다.
- Rust: `x11rb` + `xfixes` 기능. 붙여넣기는 `arboard` X11 백엔드로 충분하다.

### 2.5 Flatpak
- xdg-desktop-portal의 Clipboard 포털은 RemoteDesktop 또는 InputCapture 세션에 붙여 쓰는 용도다. `SelectionOwnerChanged` 신호가 있지만 원격 제어 동의 창이 뜨고, KDE 쪽 구현에 버그 보고가 이어졌다(bug 511989, 512067, 515465). 클립보드 관리기용으로 쓰기에는 맞지 않는다.
- Flatpak 1.15 이상은 `wp_security_context_v1`로 샌드박스 클라이언트에 표지를 붙여 연결한다. sway와 Hyprland는 표지가 붙은 클라이언트에게 `wlr`/`ext` data-control을 특권 전역으로 보고 숨긴다(agy가 소스 확인, 나는 미확인). 따라서 wlroots 계열에서는 Flatpak판 Clip이 Wayland 감시를 못 한다.
- KWin도 security-context를 지원하고 특권 인터페이스를 거른다. data-control이 그 목록에 드는지는 출처가 엇갈려 미확인. 첫 시제품에서 Flatpak과 deb를 나란히 돌려 확인한다.
- X11 경로(`--socket=x11` 또는 fallback-x11)는 샌드박스에서도 XFixes가 된다.
- GNOME 확장은 호스트에 깔리고 Flatpak 앱과 세션 버스로 이어진다. 앱 ID(`io.github.from104.glasslet…`) 아래 이름은 Flatpak 앱이 별도 권한 없이 소유할 수 있다. 데몬이 그 이름을 소유하고 확장이 호출하는 구조로 하면 추가 권한이 필요 없다. 확장이 이름을 소유하는 반대 구조라면 앱에 `--talk-name`이 필요하다.

### 2.6 Rust crate

| crate | 용도 | 감시 | 비고 |
|---|---|---|---|
| `wl-clipboard-rs` 0.9.5 (2026-10) | Wayland 읽기·쓰기 | `watch` 모듈(0.9.4+) | `ext` 우선, `wlr` 대체. `copy::Options::sensitive()`가 비밀 표지를 붙인다 |
| `wayland-client` + `wayland-protocols`(`staging` 기능) | data-control 직접 구현 | 가능 | `ext-data-control-v1`은 wayland-protocols 1.39(2024-12)에 들어갔다 |
| `arboard` 3.7.0 (2026-10) | 세 플랫폼 읽기·쓰기 | 없음 | Wayland는 `wayland-data-control` 기능(옵트인). `SetExtWindows`(`exclude_from_history`, `exclude_from_cloud`, `exclude_from_monitoring`), `SetExtLinux`(`exclude_from_history`, `wait`) |
| `x11rb` | X11 XFixes | 가능 | |
| `clipboard-master` 4.1.0 (2026-10) | 변화 알림 | Windows, X11, Wayland | Linux에서 `wl-clipboard-rs`에 의존 |
| `clipboard-rs` 0.3.6 (2026-12) | 읽기·쓰기·감시 | 있음 | 0.3.2부터 `wayland` 기능으로 Wayland 지원(agy 확인) |
| `ringboard-wayland` | Wayland 감시 서비스 | 가능 | 구조 참고용 |
| `zbus` | GNOME 확장과 D-Bus | | Suite에 이미 있는지 확인 후 사용 |

권장 조합: Wayland 감시는 `wl-clipboard-rs`의 `watch` 모듈로 먼저 시제품을 만들고, 이벤트 큐 분리나 MIME 선별이 부족하면 `wayland-client`로 직접 짠다. X11은 `x11rb` XFixes, Windows는 API 직접 호출. 쓰기는 `arboard`(Windows 제외 표지와 Linux 비밀 표지를 trait로 붙일 수 있다). `wl-clipboard-rs`는 `arboard`가 이미 끌어오므로 크기 부담이 적다.

### 2.7 소유권 유지, 루프, 자동 붙여넣기
- Wayland와 X11의 클립보드는 복사한 앱이 내용을 제공한다. 그 앱이 끝나면 클립보드가 빈다. Klipper가 없는 환경(sway, Hyprland, GNOME)에서는 `wl-clip-persist`처럼 소유권을 넘겨받는 선택지를 둔다. 기본값은 끔(Klipper와 충돌 방지).
- 자기 쓰기를 다시 기록하는 루프는 자체 MIME 표지로 막는다(CopyQ `application/x-copyq-owner`, Klipper `x-kde-onlyReplaceEmpty` 관례). Clip은 `application/x-glasslet-clip-owner`를 붙인다.
- 항목을 고르면 활성 창에 바로 붙여 넣는 기능은 Wayland에서 기본으로 막힌다. 경로는 RemoteDesktop 포털 + libei, wlroots의 `zwp_virtual_keyboard_v1`, `/dev/uinput`뿐이다. 첫 판은 "고르면 클립보드에 넣기"까지만 하고 붙여넣기는 사용자 키에 맡긴다(결정 항목).
- 호출 단축키는 GlobalShortcuts 포털로 등록한다. xdg-desktop-portal-gnome은 GNOME 48부터 이 포털을 구현한다. 한 글자 키 원칙과 충돌하는지 따로 본다.

## 3. Windows

### 3.1 감시
- `AddClipboardFormatListener(hwnd)`로 등록하면 변화마다 `WM_CLIPBOARDUPDATE`가 온다. 옛 클립보드 뷰어 체인(`SetClipboardViewer`)은 쓰지 않음.
- winit은 메시지 전용 창을 주지 않으므로 `windows` crate로 `HWND_MESSAGE` 창을 따로 만들고 별도 스레드에서 메시지 루프를 돌린다. 감시 스레드는 UI와 분리.
- `GetClipboardOwner` → `GetWindowThreadProcessId` → 프로세스 이름으로 출처 앱을 얻는다. 제외 앱 목록에 쓴다.
- 같은 변화의 중복 처리는 `GetClipboardSequenceNumber`로 막는다.
- 다른 프로세스가 클립보드를 열고 있으면 `OpenClipboard`가 실패한다. 짧은 간격 재시도 몇 회로 대응.

### 3.2 Win+V 기록과의 관계
- WinRT `Windows.ApplicationModel.DataTransfer.Clipboard`에 `IsHistoryEnabled`, `GetHistoryItemsAsync`(1809+), `HistoryChanged`가 있다. 포커스를 가진 UI 스레드에서만 접근할 수 있고, 빠른 연속 복사는 기록이 놓친다(Raymond Chen). 자체 감시를 주로 하고 Win+V 기록은 가져오기 기능으로만 쓴다.
- 우리가 붙여넣기용으로 내용을 다시 넣을 때 Win+V 기록과 클라우드 클립보드에 중복이 생긴다. 다시 넣는 항목에는 `CanIncludeInClipboardHistory`=0, `CanUploadToCloudClipboard`=0을 함께 넣는다. `arboard`의 `SetExtWindows`로 된다.
- 큰 이미지나 HTML을 다시 넣을 때는 지연 렌더링(`SetClipboardData(fmt, NULL)` 후 `WM_RENDERFORMAT`/`WM_RENDERALLFORMATS`)으로 메모리와 지연을 줄인다. Ditto가 쓰는 방식이다.

### 3.3 비밀 표지
다음 등록 형식이 있으면 기록하지 않는다.
- `ExcludeClipboardContentFromMonitorProcessing`: 있기만 하면 제외(내용 무관).
- `CanIncludeInClipboardHistory`: DWORD 0이면 제외.
- `CanUploadToCloudClipboard`: DWORD 0이면 동기화 제외(로컬 기록은 사용자 설정).
- `Clipboard Viewer Ignore`: 옛 관례. KeePass 2에서는 기본으로 꺼진 선택 사항이라 기대하기 어렵다. Ditto는 프로세스 이름(`keepass.exe`, `keepassxc.exe`)으로 함께 거른다.
Chrome 시크릿 창과 Edge InPrivate도 앞의 형식을 쓴다(2024). 모든 앱이 붙이지는 않으므로 제외 앱 목록이 필요하다.

## 4. Android

### 4.1 제약
- Android 10(API 29)부터 클립보드는 기본 IME와 포커스를 가진 앱만 읽는다. 포그라운드 서비스로도 안 된다. Android 12부터 다른 앱 내용을 읽으면 "붙여넣음" 토스트가 뜬다.
- Android 12부터 자기 앱이 복사한 클립을 읽거나 `getPrimaryClipDescription()`만 부를 때는 토스트가 뜨지 않는다. 포커스를 얻으면 설명(시각, 라벨, 민감 표지)을 먼저 보고 새 항목일 때만 본문을 읽는다.
- Android 13: 복사 시 시스템 미리보기 UI가 뜨고, 약 1시간 뒤 클립보드를 자동으로 비운다. 민감 내용은 `ClipDescription.EXTRA_IS_SENSITIVE`(API 32 이하는 문자열 `android.content.extra.IS_SENSITIVE`)로 표시하라고 권한다. 이 표지는 미리보기를 가릴 뿐 포커스 앱의 읽기는 막지 않는다. 걸러 내는 일은 Clip이 직접 한다.
- 우회 사례: Join/Tasker는 ADB로 `READ_LOGS`와 다른 앱 위 표시 권한을 받아 로그에서 복사 사건을 잡고 잠깐 포커스를 얻어 읽는다. 100%가 아니고, 사용자 PC에서 ADB 명령이 필요하다. KDE Connect는 결국 알림의 "클립보드 보내기" 버튼으로 돌아갔다.
- 접근성 서비스로 감시하는 방법은 동작은 하나 접근성 API 목적 외 사용이다. 이 Suite는 장애인 사용자가 실제 접근성 서비스를 쓰므로 충돌 위험도 있다. 쓰지 않는다.

### 4.2 권장 수집 경로
1. 앱이 포커스를 얻을 때 현재 클립을 읽어 기록에 넣는다(같은 내용이면 무시).
2. 공유 대상(`ACTION_SEND` text/plain, image/*). Memo의 공유 받기 구현을 재사용한다.
3. 텍스트 선택 메뉴(`ACTION_PROCESS_TEXT`)에 "Clip에 넣기".
4. 빠른 설정 타일: 투명 액티비티를 잠깐 띄워 포커스를 얻은 뒤 읽고 닫는다. Android 14부터 `TileService.startActivityAndCollapse(Intent)`는 예외를 던지므로 `PendingIntent` 판을 쓴다. Android 15의 백그라운드 액티비티 실행 제한에 걸리는지는 실기에서 확인한다.
5. 홈 화면 위젯(Clock 위젯 구조 재사용): 최근 항목과 "지금 클립 저장" 버튼.
- 자체 IME는 클립보드를 상시 읽을 수 있는 유일한 정규 경로다. 다만 한국어 입력기를 새로 만드는 일이라 범위 밖으로 둔다.
- Clip이 클립을 다시 넣을 때 비밀 항목이면 `EXTRA_IS_SENSITIVE`를 붙인다.

## 5. 비밀 제외 규칙
기록하기 전에 아래 중 하나라도 맞으면 버린다.
- Linux: MIME `x-kde-passwordManagerHint`의 값이 `secret`. Klipper, CopyQ가 따르고 KeePassXC, Firefox가 붙인다. Bitwarden은 앱과 경로(데스크톱, 브라우저 확장)에 따라 붙는다는 말과 안 붙는다는 보고가 엇갈린다.
- Linux 추가 표지: CopyQ의 `application/x-copyq-ignore`, `application/x-copyq-secret`. macOS 관례 `org.nspasteboard.ConcealedType`, `TransientType`, `AutoGeneratedType`(nspasteboard.org)을 따르는 크로스플랫폼 앱도 있다. 셋 다 비밀이나 임시로 본다.
- Windows: 3.3의 형식.
- Android: `ClipDescription`의 `EXTRA_IS_SENSITIVE`가 true.
- 공통: 사용자 제외 앱 목록(Wayland는 출처를 모르므로 적용 불가), 사용자 정규식(카드 번호 등), 최대 크기.
- 비밀 항목도 "지금 클립보드에 무엇이 있는지"는 데몬이 알게 된다. 메모리에서 즉시 지우고(`zeroize`) 로그에 남기지 않는다.

## 6. 저장, 암호화, 동기화
- 기록은 로컬 파일 하나 또는 SQLite. 크기 상한과 보관 기간을 둔다. 이미지는 썸네일과 원본을 따로 둔다.
- 기록 파일은 암호화한다. 키는 OS 키체인(`glasslet_shell::secrets`)에 둔다. Memo 잠금(docs/MEMO-LOCK-DESIGN.md)의 암호 부분을 공용으로 올려 재사용할 수 있는지 먼저 본다.
- Drive appDataFolder 동기화: 설정과 고정 항목만 기본, 전체 기록은 선택. 올리는 내용은 클라이언트 쪽에서 암호화한다(키는 기기 간 공유 방법을 따로 정해야 함, 결정 필요). 비밀 표지 항목과 `CanUploadToCloudClipboard`=0 항목은 올리지 않는다.

## 7. CLI
`glasslet-cli clip` 하위 명령 초안: `list [--limit N] [--json]`, `get <id>`, `copy <id|-text>`, `pin <id>`, `rm <id>`, `clear`, `pause [on|off]`(감시 일시 정지). 데몬이 떠 있으면 D-Bus(Linux)나 기존 Suite IPC로 보내고, 없으면 저장소를 직접 읽는다. skills/glasslet 참조 문서에 함께 추가한다.

## 8. 결정이 필요한 것
1. GNOME 지원 방식: Shell 확장을 같이 배포할지(권장), GNOME은 "앱을 열 때 읽기"로만 할지.
2. Android 범위: 4.2의 1~5만 할지, ADB 권한 우회까지 넣을지(권장하지 않음).
3. 기록 동기화 범위와 암호 키 공유 방식.
4. 이미지와 파일 목록(`text/uri-list`)을 첫 판에 넣을지.
5. 고른 항목을 활성 창에 바로 붙여 넣을지(Wayland에서는 포털 + libei 필요), 원본 앱이 끝나도 클립보드를 유지할지.
6. Flatpak판을 Linux 주력으로 둘지. wlroots 계열에서는 Flatpak판이 Wayland 감시를 못 하고, KWin은 미확인이다.

## 9. 다음 검증
- KWin 6.5 이상에서 deb 빌드와 Flatpak 빌드가 각각 `ext_data_control_manager_v1`을 바인딩하는지 `WAYLAND_DEBUG=1`로 확인.
- 헤드리스 sway(`tools/iso/iso.sh`)에서 data-control 감시 단위 동작 확인. sway는 wlr/ext 둘 다 제공한다.
- GNOME 확장 시제품을 GNOME 48/49에서 확인.
- Windows VM에서 KeePassXC 복사 시 제외되는지 확인.

## 10. agy 교차 검증 (2026-12-13)
Antigravity CLI에 이 문서를 주고 웹 검색으로 사실 검증과 누락 조사를 맡겼다. 결과 중 KWin 6.4/6.5 변경 기록, crate 버전(crates.io API), `wl-clipboard-rs` `watch` 모듈, `arboard` `SetExtWindows`/`SetExtLinux`(소스), `clipboard-master`의 `wl-clipboard-rs` 의존은 직접 다시 확인했다. sway/Hyprland의 security-context 필터, `clipboard-rs` Wayland 지원, Mutter MR 4454/4505, bug 509065, Android 14 타일 API는 agy 출처만 있고 직접 확인하지 않았다. agy가 미확인으로 남긴 것: KWin이 Flatpak 클라이언트에 data-control을 숨기는지, Mutter에서 포커스 없는 XWayland 클라이언트가 selection을 바로 받는지.

## 출처
- ext-data-control-v1: https://wayland.app/protocols/ext-data-control-v1
- wlr-data-control(deprecated 표시): https://wayland.app/protocols/wlr-data-control-unstable-v1
- wayland-protocols MR 336: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/merge_requests/336
- KWin ext 지원 답변: https://bugs.kde.org/show_bug.cgi?id=513822 , CopyQ 6.5 베타: https://bugs.kde.org/show_bug.cgi?id=510176 , wl-copy 회귀: https://bugs.kde.org/show_bug.cgi?id=511511
- Mutter 이슈: https://gitlab.gnome.org/GNOME/mutter/-/issues/524 , https://gitlab.gnome.org/GNOME/mutter/-/issues/1602
- GNOME에서 wl-paste watch 불가: https://discourse.gnome.org/t/how-to-intercept-clipboard-operations-on-linux-wayland-mutter-gnome/19315
- GNOME 확장: https://extensions.gnome.org/extension/779/clipboard-indicator/ , GPaste GNOME 49: https://bugzilla.redhat.com/show_bug.cgi?id=2408828
- Clipboard 포털: https://docs.rs/crate/ashpd/latest/source/src/desktop/clipboard.rs , https://bugs.kde.org/show_bug.cgi?id=511989 , https://bugs.kde.org/show_bug.cgi?id=515465
- wl-clipboard-rs: https://docs.rs/wl-clipboard-rs , arboard: https://docs.rs/crate/arboard/latest , clipboard-master 포크: https://github.com/gnattu/clipboard-master , ringboard-wayland: https://docs.rs/ringboard-wayland
- Windows 클립보드 형식: https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats
- WinRT Clipboard: https://learn.microsoft.com/en-us/uwp/api/windows.applicationmodel.datatransfer.clipboard , 기록 열거: https://devblogs.microsoft.com/oldnewthing/20230302-00/?p=107889
- 시크릿 창 제외: https://tech.yahoo.com/computing/articles/chrome-incognito-just-got-even-234623225.html
- Android 보안 클립보드: https://developer.android.com/privacy-and-security/risks/secure-clipboard-handling
- Android 10 제약과 Join 우회: https://www.xda-developers.com/tasker-join-beta-clipboard-monitoring-android-10/ , https://joaoapps.com/AutoApps/Help/Info/com.joaomgcd.join/android_10_read_logs.html , https://bugs.kde.org/show_bug.cgi?id=428167
- 비밀 MIME 표지: https://invent.kde.org/plasma/plasma-workspace/-/blob/637cd0bf62e419b8038cb9b1565089fbd341ee7a/klipper/klipper.cpp , https://bugzilla.mozilla.org/show_bug.cgi?id=1701974 , https://community.bitwarden.com/t/linux-prevent-passwords-from-being-stored-in-clipboard-manager-history/94231
- KWin 변경 기록: https://kde.org/announcements/changelogs/plasma/6/6.3.5-6.4.0/ , https://kde.org/announcements/changelogs/plasma/6/6.4.5-6.5.0/ , KGuiAddons 교착: https://bugs.kde.org/show_bug.cgi?id=509065
- GNOME X11 세션: https://gitlab.gnome.org/GNOME/mutter/-/merge_requests/4454 , https://gitlab.gnome.org/GNOME/mutter/-/merge_requests/4505
- security-context: https://wayland.app/protocols/security-context-v1 , https://github.com/swaywm/sway/blob/master/sway/server.c
- Flatpak D-Bus 권한: https://docs.flatpak.org/en/latest/sandbox-permissions.html , Clipboard 포털: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Clipboard.html , GlobalShortcuts: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html
- crate: https://github.com/YaLTeR/wl-clipboard-rs/releases , https://github.com/1Password/arboard/blob/master/src/platform/windows.rs , https://github.com/DoumanAsh/clipboard-master , https://github.com/ChurchTao/clipboard-rs/pull/83
- 소유권 유지와 표지: https://github.com/Linus789/wl-clip-persist , https://copyq.readthedocs.io/en/latest/security.html , https://nspasteboard.org/
- Windows 지연 렌더링: https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-operations
- Android 복사·붙여넣기: https://developer.android.com/develop/ui/views/touch-and-input/copy-paste , Android 14 변경: https://developer.android.com/about/versions/14/behavior-changes-14
