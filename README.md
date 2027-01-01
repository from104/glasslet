# Glasslet Suite

[English](README-en.md)

키보드만으로 쓰는, 유리판 같은 작은 데스크톱 앱 모음.

![넓은 창의 Glasslet Calc: 단위 모드와 옆의 기록](docs/screenshot.png)

Glasslet은 Rust와 [Slint](https://slint.dev)로 만든 네이티브 프로그램 모음이다. 웹 엔진 없음. 앱마다 작은 실행 파일이 따로 있고 생김새, 설정 폴더, 유리 부품은 공유한다.

## Glasslet을 쓰는 이유

- **모든 기능을 키보드로.** 동작마다 한 키나 짧은 단축키 지정. 장애가 있는 사람을 위한 설계. 데스크톱의 고정 키도 그대로 동작.
- **비쳐 보이는 유리.** 테두리 없는 반투명 창, 색조와 투명도 슬라이더. 유리는 앱이 직접 그려서 어느 데스크톱에서나 같게 보임.
- **작고 빠름.** 웹 엔진도 JavaScript도 없음.
- **파일은 평범한 그대로.** Calc는 QCalc의 JSON과 CSV를 읽고 쓰고, Memo는 메모 하나를 보통 `.md` 파일 하나로 저장.
- **한국어와 영어.** 시스템 언어를 따르거나 설정에서 선택.

## 앱

| 앱 | 실행 파일 | 하는 일 | 상태 |
|---|---|---|---|
| [Glasslet Calc](crates/glasslet-calc/README.md) | `glasslet-calc` | [QCalc](https://github.com/from104/qcalc)의 후속작. 계산·단위·환율·진법·수식 다섯 계산기, 64자리 정밀도, 기록 | 동작함, QCalc 0.13.7 기능 전부 |
| [Glasslet Memo](crates/glasslet-memo/README.md) | `glasslet-memo` | 바탕화면의 유리 스티커 메모. md 파일로 저장. 목록, 보드, 공유, 휴지통, 잠금(암호화) | 0.3.0에 포함, 0.4.1에 잠금 |
| [glasslet-cli](crates/glasslet-cli/README.md) | `glasslet-cli` | 스크립트용 명령줄 도구 하나에 앱마다 하위 명령 | `calc`, `clock`, `day`, `memo`, `todo` 동작 |
| [Glasslet Clock](crates/glasslet-clock/README.md) | `glasslet-clock` | 트레이에 사는 유리 시계(바늘·플립 시계판). 알람(음력도), 타이머, 스톱워치, 세계 시계, Android 홈 화면 위젯 | 0.3.0에 포함, 0.4.7에 플립 시계와 위젯 두 가지, 0.4.8에 유리 타일 화면과 위젯 하나 |
| [Glasslet Day](crates/glasslet-day/README.md) | `glasslet-day` | 구글 캘린더와 같은 키·마우스로 쓰는 달력. 일·4일·주·월·목록 보기, 음력, 구글 캘린더나 CalDAV와 양방향 동기화 | 첫 버전, 0.4.0에 포함 |
| [Glasslet Todo](crates/glasslet-todo/README.md) | `glasslet-todo` | 구글 태스크와 같은 키·마우스로 쓰는 할 일 목록. 목록, 하위 할 일, 마감일, 구글 태스크와 양방향 동기화 | 첫 버전, 0.4.0에 포함 |

## 빌드와 실행

Rust 1.95 이상 필요. Linux 앱은 Qt 6를 쓰므로 Qt 6와 fontconfig, freetype, xkbcommon, OpenGL, OpenSSL 개발 헤더도 필요(Debian/Ubuntu: `qt6-base-dev qmake6 libfontconfig-dev libfreetype-dev libxkbcommon-dev libgl-dev libssl-dev`).

워크스페이스에 프로그램이 여럿이므로 `-p`로 실행 대상을 고른다:

```sh
cargo run --profile fast -p glasslet-calc    # 평소 실행: 고치면 몇 초 만에 다시 빌드
cargo run --profile fast -p glasslet-memo
cargo run --profile fast -p glasslet-clock
cargo run --profile fast -p glasslet-day
cargo run --profile fast -p glasslet-todo
cargo run --profile fast -p glasslet-cli -- calc "2^64+1"
```

`fast` 프로필은 최적화는 하되 전체 LTO를 건너뛰며 `target/fast/`에 빌드한다. 패키지에 들어가는 작은 실행 파일은 `release` 프로필로 만든다:

```sh
cargo build --release      # 모든 앱, target/release/
cargo test                 # 모든 crate
```

코드 구조, 규칙, 헤드리스 화면에서 확인하는 법: [DEVELOP.md](DEVELOP.md).

## 저장 위치

| 무엇 | Linux | Windows | macOS |
|---|---|---|---|
| 설정 (앱마다 폴더: `calc/`, `memo/` …) | `~/.config/glasslet/` | `%APPDATA%\glasslet\` | `~/Library/Application Support/glasslet/` |
| Memo의 메모 (md 파일) | `~/.local/share/glasslet/memo/` | `%APPDATA%\glasslet\memo\` | `~/Library/Application Support/glasslet/memo/` |
| Day의 일정(.ics 파일)과 Todo의 할 일 | `~/.local/share/glasslet/day/`, `…/todo/` | `%APPDATA%\glasslet\day\`, `…\todo\` | `~/Library/Application Support/glasslet/day/`, `…/todo/` |
| 오류 로그 (`<앱>.log`) | `~/.local/state/glasslet/logs/` | `%LOCALAPPDATA%\glasslet\logs\` | `~/Library/Logs/glasslet/` |

`GLASSLET_CONFIG_DIR`로 설정 폴더를, `GLASSLET_MEMO_DIR`, `GLASSLET_DAY_DIR`, `GLASSLET_TODO_DIR`(또는 각 앱 설정)로 해당 앱의 데이터 폴더를 옮긴다. 구글 로그인과 CalDAV 비밀번호는 시스템 키체인에 저장하며 이 폴더에는 남기지 않는다.

## 패키지

GitHub 릴리스마다 형식별로 Suite 전체가 든 패키지가 하나씩 있다: deb와 rpm(`glasslet-suite`), Flatpak, Windows MSI. Windows는 winget에도 있다. 그 밖의 스토어 배포 없음. Clock이 하루 한 번 새 릴리스를 확인하며 MSI, deb, rpm은 그 자리에서 업데이트한다. macOS 패키지 없음, macOS는 시험할 수 없어 빌드를 확인하지 않는다. `packaging/build.sh <대상>`으로 직접 빌드도 가능. [DEVELOP.md](DEVELOP.md#패키지)와 [PACKAGING-PLAN.md](docs/PACKAGING-PLAN.md) 참고.

### 한 줄 설치

```sh
curl -fsSL https://glasslet.atit.app/install.sh | sh      # Linux x86_64
```

```powershell
irm https://glasslet.atit.app/install.ps1 | iex           # Windows 10, 11 (PowerShell)
```

최신 릴리스의 패키지를 받아 같은 릴리스의 `SHA256SUMS`로 확인한 뒤 설치한다. Linux는 이미 설치된 형식을 따르고, 없으면 apt가 있을 때 deb, dnf·zypper가 있을 때 rpm, 그 밖에는 Flatpak(`--user`)을 고른다. deb·rpm은 sudo를, MSI는 관리자 권한을 한 번 묻는다. 같은 판이 있으면 아무것도 하지 않고, 설치된 판이 더 새것이어도 내리지 않는다. `GLASSLET_FORMAT=deb|rpm|flatpak`로 형식을, `GLASSLET_VERSION=0.4.0`으로 판을 정한다. 스크립트 원본은 [tools/install/](tools/install/).

### winget (Windows)

```powershell
winget install from104.GlassletSuite
```

릴리스의 MSI를 그대로 설치한다. 새 버전은 릴리스마다 Microsoft의 승인을 거쳐 올라오므로 GitHub 릴리스보다 늦을 수 있다.

### 패키지 직접 설치

```sh
sudo apt install ./glasslet-suite_0.4.8_amd64.deb
sudo dnf install ./glasslet-suite-0.4.8-1.x86_64.rpm
flatpak install --user GlassletSuite-0.4.8-x86_64.flatpak
```

Flatpak은 `--user`와 시스템 중 한 곳에만 설치한다. 둘 다 있으면 Flatpak은 `--user` 쪽을 실행하고 메뉴 아이콘도 그쪽이 우선하므로, 거기 남은 옛 판이 새로 설치한 시스템 판을 가린다. `flatpak list --app`에 둘 다 보이면 `flatpak uninstall --user io.github.from104.glasslet`로 사용자 쪽을 제거한다(메모와 설정은 유지).

설정과 메모는 패키지마다 따로 둔다. Flatpak이 앱 폴더를 자기 샌드박스 안으로 옮기기 때문. deb·rpm은 `~/.config/glasslet`과 `~/.local/share/glasslet`, Flatpak은 `~/.var/app/io.github.from104.glasslet/config/glasslet`과 `…/data/glasslet`을 쓴다. 한 컴퓨터에서는 패키지 하나만 사용. 옮길 때는 양쪽에서 구글 동기화를 켜거나, 앱을 모두 닫고 폴더를 복사한다.

0.4.0 이후 Snap 없음. 0.4.0 Snap은 실행되지 않았고, strict Snap은 UNIM 입력기(한글·음성 입력)에 닿을 수 없다. 0.4.0 Snap의 설정과 메모는 `~/snap/glasslet/current/.config/glasslet`과 `…/.local/share/glasslet`에 있다. 위의 deb나 Flatpak 폴더로 복사한 뒤 `sudo snap remove glasslet`.

Calc, Memo, Clock, Day, Todo는 Android에서도 앱 하나씩으로 빌드된다([MOBILE-BUILD.md](docs/MOBILE-BUILD.md)). 릴리스마다 앱별 APK 첨부(`GlassletCalc-0.4.8-android.apk` …), 모두 같은 키로 서명. 스토어 등록 없음.

패키지에 서명 없음. Windows에서는 처음에 SmartScreen이 '알 수 없는 게시자' 경고를 띄운다. *추가 정보*를 누른 뒤 *실행*을 선택한다.

## Crate

| Crate | 담긴 것 |
|---|---|
| [glasslet-shell](crates/glasslet-shell/README.md) | 모든 앱이 함께 쓰는 Rust 부분: 디스플레이 서버 선택, 창 도우미, 설정 폴더, 원자적 저장, 로컬 시간, 고정 키 |
| [glasslet-ui](crates/glasslet-ui/README.md) | 함께 쓰는 Slint 유리 UI: 창 껍데기, 메뉴, 대화상자, 토스트, 색조, 아이콘, 설정·도움말 화면 |
| [glasslet-calc-core](crates/glasslet-calc-core/README.md) | Calc 엔진: 64자리 연산, 단위, 환율, 진법, 수식, 기록. UI 없음 |
| [glasslet-memo-core](crates/glasslet-memo-core/README.md) | Memo 로직: 폴더 속 md 파일, 보드, 검색, 휴지통. UI 없음 |
| glasslet-clock-core | Clock 로직: 알람, 타이머, 스톱워치, 알림, 파일. UI 없음 |
| glasslet-cal-core | 공용 달력: 음력(1900~2050), 공휴일, 반복 규칙. UI 없음 |
| glasslet-day-core, glasslet-todo-core | Day의 일정(.ics 파일), Todo의 목록과 할 일. UI 없음 |
| glasslet-google, glasslet-drive | 구글 로그인, Drive 앱 데이터 폴더 |
| glasslet-memo-sync, glasslet-settings-sync, glasslet-day-sync, glasslet-todo-sync | 동기화: 메모와 설정은 Drive로, 일정은 구글 캘린더나 CalDAV로, 할 일은 구글 태스크로 |

## 문서

Suite가 지키는 것과 모든 앱이 따르는 규칙: [docs/PHILOSOPHY.md](docs/PHILOSOPHY.md). 설계, 계획, 검토 문서: [docs/](docs/README.md). 변경 내역: [CHANGELOG.md](CHANGELOG.md). 계획: [ROADMAP.md](ROADMAP.md).

## 기여하기

번역, 접근성, 버그 신고: [CONTRIBUTING.md](CONTRIBUTING.md). 빌드와 코드 구조: [DEVELOP.md](DEVELOP.md).

## 라이선스

Glasslet 코드는 [MIT](LICENSE) 라이선스. 앱은 [Slint](https://slint.dev)를 [Royalty-free License 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md)으로 사용한다. 따라서 앱마다 자기소개 화면(Calc는 정보 화면, 나머지 앱은 설정 맨 아래)에 "Made with Slint"를 표시하며 아래에 배지도 단다. 제3자의 글꼴, 아이콘, 데이터, 크레이트는 각자의 라이선스를 따른다. [docs/LICENSES.md](docs/LICENSES.md)와 모든 패키지에 포함되는 [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) 참고.

[![#MadeWithSlint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png "#MadeWithSlint")](https://slint.dev)
