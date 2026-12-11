# 패키징 계획: Suite 0.3.0 (MSI 자동 업데이트, deb, rpm, Snap, Flatpak)

> 0.4.0 이후 Snap 제외(2026-12-12). 0.4.0 Snap은 실행되지 않았고 strict Snap은 UNIM 입력기에 닿을 수 없음. 아래 Snap 항목은 기록으로 남김.

2026-12-02, 기현님 요청과 결정.

## 0. 정해진 것 (기현님 2026-12-02)

- 태그는 **`v0.3.0` 하나**(앱별 태그 안 씀, SUITE-PLAN의 `calc-v0.3.0` 방식은 버림).
- **AppImage는 뺌.**
- Snap·Flatpak은 0.2의 이름을 다시 씀: Snap `glasslet`, Flatpak `io.github.from104.glasslet`.
- **스토어(Snap Store, Flathub)에 올리지 않음.** 모든 패키지는 GitHub 릴리스의 첨부 파일로만 배포.
- MSI는 **perMachine 유지**.
- **코드 서명 안 함.**
- **자동 업데이트는 0.3.0에 넣음.**

## 1. 지금 상태

| 형식 | 있는 것 | 문제 |
|---|---|---|
| deb, rpm | `packaging/build.sh`가 손으로 `dpkg-deb`, `rpmbuild` | `glasslet-calc` 실행파일 하나만 담음 |
| AppImage | `build.sh appimage`, release.yml | 뺄 것 |
| Flatpak | `packaging/flatpak/io.github.from104.glasslet.calc.yml`, 소스에서 빌드 | Calc만 |
| Snap | `packaging/snap/snapcraft.yaml`, deb를 풀어 담음, core22 | Calc만 |
| MSI | `crates/glasslet-calc/wix/main.wxs`(WiX 3, cargo-wix), perMachine, `MajorUpgrade` | Calc만, 업데이트 없음 |
| setup.exe | `packaging/windows/glasslet-calc.nsi` | Calc만. MSI와 겹침 |

Memo와 Clock은 `.desktop`, metainfo, 아이콘 설치 규칙이 아직 없어요(아이콘 파일은 `packaging/icons/`에 있음).

## 2. 요약

- **형식마다 패키지 하나에 앱 넷**(calc, memo, clock, cli). SUITE-PLAN의 "`glasslet-suite` 하나" 결정 그대로.
- 스토어가 없으니 **업데이트는 앱이 스스로 알려요.** 모든 형식에서 Clock이 하루 한 번 GitHub 릴리스를 확인해요. Windows(MSI)는 받아서 설치까지 하고, Linux 형식은 알리고 맞는 파일을 받아 설치 명령을 띄워요(아래 4.4).
- 0.2의 Flatpak id와 Snap 이름을 다시 쓰니, 0.2 파일 위에 0.3 파일을 깔면 그대로 올라가고 설정 폴더도 유지돼요.

## 3. Windows: 자동 업데이트 MSI

### 3.1 스위트 MSI
- cargo-wix는 crate 하나 기준이라, 스위트용 `packaging/windows/glasslet-suite.wxs`를 따로 두고 **WiX 4 이상 CLI**(`dotnet tool install --global wix`, `wix build`)로 빌드해요. WiX 3은 GitHub의 새 Windows 이미지에서 빠지는 중이에요.
- 담는 것: `glasslet-calc.exe`, `glasslet-memo.exe`, `glasslet-clock.exe`, `glasslet-cli.exe`, 시작 메뉴 바로가기 셋, `glasslet-cli`를 PATH에(선택 기능).
- **UpgradeCode는 0.2와 Calc MSI의 것(`CB0FD5B9-…`)을 그대로** 써요(구현하며 바꿈). 같은 제품의 새 버전이 되니 `MajorUpgrade` 하나로 0.2가 깔끔히 대체돼요. 이 값은 앞으로도 바꾸면 안 돼요.
- **perMachine**(결정). 0.2와 같은 범위라 옛 버전을 지울 수 있어요. 업데이트마다 UAC 확인이 한 번 떠요.
- setup.exe(NSIS)는 MSI와 할 일이 같으니 뺄 것을 추천해요. 자동 업데이트도 MSI 하나만 다루면 돼요.
- 자동 시작은 MSI가 켜지 않아요. 앱 설정 페이지가 이미 켜고 꺼요.

### 3.2 서명 없이 내보낼 때
- 처음 받을 때 SmartScreen이 "알 수 없는 게시자" 경고를 띄워요. [추가 정보] → [실행]으로 넘어가야 해요. README와 릴리스 노트에 이 단계를 적어요.
- UAC 창의 게시자도 "알 수 없음"으로 나와요.
- 업데이트의 무결성은 **같은 릴리스의 `SHA256SUMS`**로 확인해요. 둘 다 GitHub에서 TLS로 받으니 전송 중 변조는 막지만, GitHub 계정이 털리면 막지 못해요. 서명이 없는 한 이게 한계예요.

## 4. Linux

### 4.1 deb, rpm
- `build.sh`의 `stage()`를 앱 셋 + cli로 넓혀요. 각 앱에 `.desktop`과 metainfo(`io.github.from104.glasslet.memo`, `…clock`)를 새로 만들어요. 지금처럼 손으로 만드는 방식을 유지해요(cargo-deb, cargo-generate-rpm은 crate 하나 기준이라 얻는 게 적어요).
- 이름 `glasslet-suite`. deb: `Provides/Replaces/Conflicts: glasslet, glasslet-calc`. rpm: `Obsoletes: glasslet < 0.3, glasslet-calc < 0.3.1`. `/usr/bin/glasslet` 링크는 한 릴리스 더.
- Clock 소리용 재생기(`pipewire-bin | pulseaudio-utils | alsa-utils`)를 Recommends로.
- 빌드는 지금처럼 Ubuntu 22.04에서(glibc가 낮아야 여러 배포판에서 돌아요).

### 4.2 Snap
- 이름 `glasslet`, 한 snap에 앱 넷: `glasslet.calc`, `glasslet.memo`, `glasslet.clock`, `glasslet.cli`. 같은 snap 안이라 데이터 폴더(`$SNAP_USER_DATA`)를 함께 써서 Memo→Clock 알림이 그대로 돼요.
- base는 core24로. Clock·Memo 자동 시작은 snap의 `autostart:` 키.
- 스토어 밖 파일이라 설치는 `sudo snap install --dangerous glasslet_0.3.0_amd64.snap`이고, **스토어 자동 업데이트도 없고 strict 확인도 건너뛰어요.** 명령 이름도 `glasslet.calc` 꼴이에요(alias는 스토어에서만 받음).
- 솔직히 스토어 없이는 Snap이 deb보다 나은 점이 거의 없어요. 계속 낼지는 0.3.0 뒤에 다시 봐요.

### 4.3 Flatpak
- id `io.github.from104.glasslet`(0.2와 같음) 하나에 앱 셋. Flatpak은 id로 시작하는 desktop 파일만 내보낼 수 있는데, `io.github.from104.glasslet.calc.desktop`, `….memo.desktop`, `….clock.desktop`은 모두 그 조건에 맞아요. 창의 app id도 지금 그대로 맞아요.
- 앱 셋이 한 샌드박스를 쓰니 Memo→Clock 알림 폴더가 공유돼요(앱마다 따로 만들면 이게 깨져요).
- finish-args 추가: 알림 `--talk-name=org.freedesktop.Notifications`, 트레이 `--talk-name=org.kde.StatusNotifierWatcher`.
- 배포는 `flatpak build-bundle`로 만든 `.flatpak` 파일 하나. 설치는 `flatpak install --user GlassletSuite-0.3.0-x86_64.flatpak`. 번들은 `flatpak update`로 올라가지 않아요. Flathub에 안 올리니 빌드 중 네트워크 사용(지금 방식)도 그대로 둬도 돼요.
- 런타임(`org.freedesktop.Platform 25.08`)은 사용자가 Flathub 원격에서 받아야 해요. 번들 메타데이터에 Flathub 주소를 넣어(`--runtime-repo`) 처음 설치 때 자동으로 받게 해요.

### 4.4 Linux에서 업데이트 받기
스토어도 저장소도 없으니, 앱이 형식을 알아내서 그 형식에 맞는 파일과 명령을 줘요.

| 형식 | 알아내는 법 | 업데이트 |
|---|---|---|
| MSI | 실행 파일 옆 `package.txt`가 `msi` | 아래 5절 |
| deb | `/usr/share/glasslet/package`가 `deb` | `.deb`를 받아 `pkexec apt-get install -y 파일` 실행 |
| rpm | 같은 파일이 `rpm` | `.rpm`을 받아 `pkexec dnf install -y 파일`(dnf가 없고 zypper가 있으면 zypper) 실행 |
| Flatpak | `FLATPAK_ID` 환경 변수 | 샌드박스 안에서는 스스로 못 깔아요. 받을 파일 주소와 `flatpak install --user …` 명령을 알림에 보여 주고 클립보드에 복사 |
| Snap | `SNAP` 환경 변수 | 위와 같이 주소와 `sudo snap install --dangerous …` 명령을 보여 줌 |
| 그 밖 | 표시 파일 없음(zip, 소스 빌드, macOS) | 알리고 릴리스 페이지만 열어요. 절대 설치하지 않아요 |

`pkexec`이 비밀번호 창을 띄우고, 그 입력은 사용자가 해요. 받은 파일은 `SHA256SUMS`로 확인해요.
apt·dnf 저장소(GitHub Pages)를 두면 이 칸이 `apt upgrade` 한 줄로 끝나지만, GPG 키 관리가 따르니 0.3.0에서는 하지 않고 나중에 다시 봐요.

## 5. 자동 업데이트 설계 (모든 형식 공통)

- 코드: `glasslet-shell::update`(feature로 켬). Calc가 이미 쓰는 `ureq` + `native-tls`를 써서 새 의존성은 없어요. 버전 비교는 semver 세 자리만 직접.
- 확인: GitHub `releases/latest` API를 **하루 한 번**, 트레이에 늘 있는 **Clock만** 맡아요(TLS를 Clock에만 넣어 크기를 아낌, Clock +0.44 MB). 마지막 확인 시각은 `<state>/clock/update.json`. Clock 설정에 "매일 업데이트 확인"(기본 켬)과 "지금 업데이트 확인". Calc·Memo나 CLI는 Clock 수신함에 `update.check`를 보내 같은 확인을 부를 수 있어요(버튼은 아직 없음). 시험 실행·개발 빌드에서는 확인하지 않고, `GLASSLET_UPDATE_URL`(시험 실행에서만)로 가짜 릴리스를 줄 수 있어요. 그때도 설치는 절대 안 해요.
- 새 버전이 있으면 Clock 창을 띄우고 확인 대화상자 "Glasslet 0.3.1이 나왔습니다", 릴리스 노트 첫 줄들, [예] [아니요]. Windows에는 버튼 있는 알림이 없어서 창 안에서 물어요. '아니요'면 그 버전은 매일 확인에서 다시 묻지 않아요(update.json "skip", 설정의 지금 확인은 여전히 보여 줌). 조용히 혼자 깔지는 않아요.
- Windows 적용: MSI와 `SHA256SUMS`를 Clock의 상태 폴더(`update/`)에 받고 → 해시 확인 → Memo에 수신함으로 `quit`(저장하고 끝냄), Calc는 `taskkill`(강제 아님, 창 닫기) → `msiexec /i … /passive /norestart` → **성공하든 실패하든 UAC에서 거절하든** Clock을 다시 띄워요(`cmd`의 `&`로 이음). Clock 자신은 MSI를 띄운 뒤 끝나요. 받을 주소는 이 저장소의 `releases/download/` 아래, 정해진 파일 이름, 더 높은 버전만 받아들여요.
- Linux 적용: 4.4의 표대로.
- 릴리스 파일 이름을 고정해요: `GlassletSuite-<ver>-x86_64.msi`, `glasslet-suite_<ver>_amd64.deb`, `glasslet-suite-<ver>-1.x86_64.rpm`, `GlassletSuite-<ver>-x86_64.flatpak`, `glasslet_<ver>_amd64.snap`, `SHA256SUMS`. 업데이트 코드는 이 이름으로 첨부 파일을 찾아요.
- 시험: 가짜 릴리스 JSON을 주는 `GLASSLET_UPDATE_URL`로 헤드리스에서(확인됨: 새 버전 대화상자, 최신 알림, 연결 실패 알림, 설정 줄). MSI 버전은 숫자만 되니 Windows VM에서 0.3.0 → 0.3.1로 시험해야 해요(미확인).

## 6. 순서

| 순서 | 할 일 | 확인 |
|---|---|---|
| 1 | Memo·Clock의 `.desktop`, metainfo, 아이콘 설치 규칙 | 모든 형식의 바탕 |
| 2 | deb·rpm을 `glasslet-suite`로, AppImage·setup.exe 제거(build.sh, release.yml) | 헤드리스로 설치 확인 |
| 3 | Snap `glasslet` 앱 넷, Flatpak `io.github.from104.glasslet` 앱 셋 | 로컬 빌드, 0.2 파일 위에 설치 |
| 4 | 스위트 MSI(WiX 4) + 옛 Calc MSI 대체 | Windows VM에서 0.2 위에 설치 |
| 5 | `glasslet-shell::update` + Clock 확인 + 정보 페이지 버튼 + 형식별 적용 | 가짜 릴리스로 헤드리스, MSI는 VM |
| 6 | release.yml이 고정 이름과 `SHA256SUMS`를 올리게 | 태그 없이 workflow_dispatch로 시험 |
| 7 | CHANGELOG·README의 패키지 문장 고치기 | 패키지 이름·id가 바뀌므로 |

자동 업데이트는 그것이 들어간 버전부터 동작하니, 0.3.0에 넣기로 한 결정대로 5번까지 끝나야 0.3.0을 내요.

## 7. 구현 상태 (2026-12-02, devel 로컬)

| 단계 | 상태 |
|---|---|
| 1 desktop·metainfo | 됨. `appstreamcli validate` 통과 |
| 2 deb·rpm | 됨. deb는 만들어 내용 확인. rpm은 여기에 `rpmbuild`가 없어 CI에서 처음 만들어짐 |
| 3 Snap·Flatpak | 파일 작성됨. 여기에 Flatpak SDK 25.08·rust 확장이 없고 Snap 빌드 환경도 없어 **빌드 미확인** |
| 4 MSI | wxs 작성됨(XML 검사만). **Windows 빌드·0.2 위 설치 미확인** |
| 5 자동 업데이트 | 됨. 단위 테스트(SHA-256 표준 벡터, 버전, 릴리스 JSON, 표시 파일, 하루 간격), Windows `cargo check`, 헤드리스 화면 확인. **실제 설치 경로(MSI, pkexec)는 미확인** |
| 6 release.yml | 됨. 실제 실행은 미확인 |
| 7 문서 | 됨 |
