# 패키징 계획: Suite 0.3.0 (MSI 자동 업데이트, deb, rpm, Snap, Flatpak)

2026-12-02, 기현님 요청. 태그는 **`v0.3.0` 하나**로 정함(앱별 태그 안 씀, SUITE-PLAN의 `calc-v0.3.0` 방식은 버림).

## 1. 지금 상태

| 형식 | 있는 것 | 문제 |
|---|---|---|
| deb, rpm | `packaging/build.sh`가 손으로 `dpkg-deb`, `rpmbuild` | `glasslet-calc` 실행파일 하나만 담음 |
| AppImage | `build.sh appimage`, release.yml | 실행파일 하나만, 업데이트 없음 |
| Flatpak | `packaging/flatpak/io.github.from104.glasslet.calc.yml`, 소스에서 빌드 | Calc만, 빌드 중 네트워크 사용(Flathub 불가) |
| Snap | `packaging/snap/snapcraft.yaml`, deb를 풀어 담음, core22 | Calc만 |
| MSI | `crates/glasslet-calc/wix/main.wxs`(WiX 3, cargo-wix), perMachine, `MajorUpgrade` | Calc만, 업데이트 없음, 서명 없음 |
| setup.exe | `packaging/windows/glasslet-calc.nsi` | Calc만 |

Memo와 Clock은 `.desktop`, metainfo, 아이콘 설치 규칙이 아직 없어요(아이콘 파일은 `packaging/icons/`에 있음).

0.2의 Flatpak id는 `io.github.from104.glasslet`, Snap 이름은 `glasslet`이었어요. 0.3.0은 아직 나가지 않았으니, 지금 CHANGELOG에 적힌 "Flatpak·Snap은 새 앱(`…glasslet.calc`)으로 따로 깔림"은 아직 바꿀 수 있어요.

## 2. 추천 요약

- **패키지 하나에 앱 넷**(calc, memo, clock, cli). SUITE-PLAN의 "`glasslet-suite` 하나" 결정 그대로.
- **AppImage는 뺌.** 기현님 판단에 동의해요. AppImage는 실행 진입점이 하나라 앱 셋을 담기 어색하고, 트레이 상주와 자동 시작(Clock, Memo)이 불편하고, 업데이트는 따로 도구(AppImageUpdate)가 있어야 해요.
- **업데이트는 형식마다 그 형식의 길로**: Flatpak·Snap은 스토어가, deb·rpm은 우리 저장소(apt·dnf)가, Windows는 앱 안의 업데이트 확인 + MSI가 맡아요.
- **0.2의 id와 이름을 다시 씀**: Flatpak `io.github.from104.glasslet`, Snap `glasslet`. 그러면 0.2 사용자가 저절로 0.3으로 올라오고 설정 폴더도 그대로예요.

## 3. Windows: 자동 업데이트 MSI

### 3.1 스위트 MSI
- cargo-wix는 crate 하나 기준이라, 스위트용 `packaging/windows/glasslet-suite.wxs`를 따로 두고 **WiX 4 이상 CLI**(`dotnet tool install --global wix`, `wix build`)로 빌드해요. WiX 3은 GitHub의 새 Windows 이미지에서 빠지는 중이에요.
- 담는 것: `glasslet-calc.exe`, `glasslet-memo.exe`, `glasslet-clock.exe`, `glasslet-cli.exe`, 시작 메뉴 바로가기 셋, `glasslet-cli`를 PATH에(선택 기능).
- **새 UpgradeCode**(스위트)와 함께, 옛 Calc MSI의 UpgradeCode `CB0FD5B9-…`를 `<Upgrade>`로 찾아 지워요. 그래야 0.2 Glasslet이 깔끔히 대체돼요.
- **InstallScope는 perMachine 유지**를 추천해요. 0.2가 perMachine이라 같은 범위여야 옛 버전을 지울 수 있어요. 대가는 업데이트마다 UAC 확인 한 번이에요. (perUser로 바꾸면 확인 없이 조용히 업데이트되지만 0.2를 자동으로 지우지 못해요.)
- 설치 끝에서 Clock·Memo 자동 시작은 넣지 않아요. 앱의 설정 페이지가 이미 자동 시작을 켜고 끄니까요.

### 3.2 업데이트 확인과 적용
- 코드: `glasslet-shell`에 `update` 모듈(feature로 켬). Calc가 이미 쓰는 `ureq` + `native-tls`를 그대로 써서 새 의존성은 없어요.
- 확인: GitHub `releases/latest` API를 **하루 한 번**. 트레이에 늘 있는 **Clock이 맡고**, 각 앱의 정보 페이지에는 "업데이트 확인" 버튼. 끌 수 있는 설정(기본 켬)과, 확인만 하고 알리기 / 받아서 알리기 중 고르기.
- 새 버전이 있으면 시스템 알림 "Glasslet 0.3.1이 나왔어요 [설치] [나중에]". 자동으로 조용히 깔지는 않아요(무엇이 바뀌는지 사용자가 정함).
- 적용: 릴리스의 `GlassletSuite-x.y.z-x86_64.msi`와 `SHA256SUMS`를 `%TEMP%`에 받고, 해시와 Authenticode 서명을 확인한 뒤, 떠 있는 Glasslet 앱들에 instance 수신함으로 "저장하고 끝내기"를 보내고, `msiexec /i … /passive`를 띄우고 자기도 끝나요. MSI의 `MajorUpgrade`가 옛 버전을 지우고 새로 깔아요. 설치 후 Clock을 다시 띄우는 건 MSI의 마지막 동작(CustomAction)으로.
- 추가로 **winget** 매니페스트(SUITE-PLAN에 있던 것). `winget upgrade`로도 올라가요. 매니페스트는 release 워크플로가 winget-pkgs에 PR로 보내요.

### 3.3 서명
서명 없는 MSI는 SmartScreen 경고가 뜨고, 업데이트 경로에서 서명 확인을 할 수 없어요. 무료로는 **SignPath Foundation**(오픈소스 대상, 심사 필요), 유료로는 **Azure Trusted Signing**(월 몇 달러)이 현실적이에요. 정해지기 전까지는 해시 확인만 하고, 그 사실을 릴리스 노트에 적어요.

## 4. Linux

### 4.1 deb, rpm
- `build.sh`의 `stage()`를 앱 셋 + cli로 넓혀요. 각 앱에 `.desktop`과 metainfo(`io.github.from104.glasslet.memo`, `…clock`)를 새로 만들어요. 지금처럼 손으로 만드는 방식을 유지해요. cargo-deb, cargo-generate-rpm도 되지만 crate 하나 기준이라 얻는 게 적어요.
- 이름 `glasslet-suite`. deb: `Provides/Replaces/Conflicts: glasslet, glasslet-calc`. rpm: `Obsoletes: glasslet < 0.3, glasslet-calc < 0.3.1`. `/usr/bin/glasslet` 링크는 한 릴리스 더.
- 의존성에 Clock 소리용 재생기(`pipewire-bin | pulseaudio-utils | alsa-utils`)를 Recommends로.
- **업데이트**: deb·rpm 파일만으로는 업데이트가 없어요. release 워크플로에서 **GitHub Pages에 서명된 apt·dnf 저장소**를 만들어요(`reprepro` 또는 `apt-ftparchive`, `createrepo_c`, GPG 키 하나). 사용자는 한 번 저장소를 추가하면 `apt upgrade`, `dnf upgrade`로 받아요. GPG 비밀키는 GitHub Secrets에만 두고, 값은 어디에도 적지 않아요.
- 빌드는 지금처럼 Ubuntu 22.04에서(glibc가 낮아야 여러 배포판에서 돌아요).

### 4.2 Snap
- 이름 `glasslet`(0.2에서 쓰던 것)으로 한 snap에 앱 넷: `glasslet.calc`, `glasslet.memo`, `glasslet.clock`, `glasslet.cli`. 명령 이름이 길면 스토어에 alias(`glasslet-calc` 등)를 요청해요.
- 한 snap 안의 앱은 데이터 폴더(`$SNAP_USER_DATA`)를 함께 써서 Memo→Clock 알림이 그대로 돼요.
- base는 core24로 올리고, Clock·Memo 자동 시작은 snap의 `autostart:` 키, 알림·트레이는 `desktop` plug로 충분한지 실기기에서 확인해요.
- 업데이트는 스토어가 자동으로 해요(stable 채널에 올리면 끝).

### 4.3 Flatpak
- id `io.github.from104.glasslet`(0.2와 같음) 하나에 앱 셋. Flatpak은 id로 시작하는 desktop 파일만 내보낼 수 있는데, `io.github.from104.glasslet.calc.desktop`, `….memo.desktop`, `….clock.desktop`은 모두 그 조건에 맞아요. 창의 app id(`…glasslet.calc`)와 desktop 파일 이름도 지금 그대로 맞아요.
- 앱 셋이 한 샌드박스를 쓰니 Memo→Clock 알림 폴더가 그대로 공유돼요. 앱마다 따로 Flatpak을 만들면 샌드박스가 갈라져서 이게 깨져요. 이것이 한 Flatpak을 추천하는 가장 큰 이유예요.
- finish-args 추가: 알림 `--talk-name=org.freedesktop.Notifications`, 트레이 `--talk-name=org.kde.StatusNotifierWatcher`, 자동 시작은 Background 포털(지금은 파일 권한으로 우회 중, ROADMAP 참고).
- **Flathub에 올리면 업데이트는 자동**(GNOME 소프트웨어, `flatpak update`). Flathub는 빌드 중 네트워크를 막으니 `flatpak-cargo-generator`로 crate 목록(`cargo-sources.json`)을 만들어 같이 올려요. `vendor/`의 winit·slint 패치는 저장소 안 경로 의존이라 문제없어요.
- Flathub 심사는 "한 앱에 여러 실행 진입점"을 따로 물을 수 있어요. 막히면 같은 id로 GitHub Pages에 자체 Flatpak 저장소(`.flatpakrepo`)를 두는 길이 있어요.

## 5. 순서와 대략의 작업량

| 순서 | 할 일 | 비고 |
|---|---|---|
| 1 | Memo·Clock의 `.desktop`, metainfo, 아이콘 설치 규칙 | 모든 형식의 바탕 |
| 2 | deb·rpm을 `glasslet-suite`로, AppImage 제거(build.sh, release.yml) | 헤드리스로 설치 확인 가능 |
| 3 | Snap `glasslet` 앱 넷, Flatpak `io.github.from104.glasslet` 앱 셋 | 로컬 빌드로 확인, 스토어 등록은 기현님 계정 |
| 4 | 스위트 MSI(WiX 4) + 옛 Calc MSI 대체 | Windows VM에서 0.2 위에 설치 시험 |
| 5 | `glasslet-shell::update` + Clock의 하루 한 번 확인 + 정보 페이지 버튼 | Windows부터. Linux 형식은 스토어·저장소가 하니 확인만 끔 |
| 6 | apt·dnf 저장소(GitHub Pages), winget 매니페스트 | GPG 키, 서명 결정 후 |
| 7 | CHANGELOG·README의 패키지 문장 고치기 | 패키지 이름·id가 바뀌므로 |

0.3.0을 1~4까지만 하고 내고, 5~6(자동 업데이트, 저장소)을 0.3.1로 미루는 것도 돼요. 단 자동 업데이트는 **그것이 들어간 버전부터** 동작하니, 0.3.0에 넣지 않으면 0.3.0 사용자는 0.3.1을 한 번 손으로 받아야 해요.

## 6. 기현님이 정할 것

1. Flatpak·Snap에 0.2의 id와 이름(`io.github.from104.glasslet`, `glasslet`)을 다시 쓸지. 추천: 다시 씀. 0.2가 스토어에 실제로 올라가 있었는지도 알려 주세요.
2. MSI 범위: perMachine 유지(UAC 한 번, 0.2 자동 제거) 추천.
3. 코드 서명: SignPath(무료, 심사) 또는 Azure Trusted Signing(유료).
4. 자동 업데이트를 0.3.0에 넣을지, 0.3.1로 미룰지.
