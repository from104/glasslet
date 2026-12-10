# Glasslet Suite

[English](README.md)

키보드로 다 쓰는, 유리판 같은 작은 데스크톱 앱 모음이에요.

![넓은 창의 Glasslet Calc: 단위 모드와 옆의 기록](docs/screenshot.png)

Glasslet은 Rust와 [Slint](https://slint.dev)로 만든 네이티브 프로그램 모음이에요. 안에 웹 엔진이 없어요. 앱마다 작은 실행 파일이 따로 있고, 생김새와 설정 폴더와 유리 부품은 함께 써요.

## Glasslet을 쓰는 이유

- **모든 기능을 키보드로.** 동작마다 한 키나 짧은 단축키가 있어요. 손가락 하나, 입에 문 젓가락, 스위치로 쓰는 사람을 위해 만들었어요. 데스크톱의 고정 키도 그대로 통해요.
- **비쳐 보이는 유리.** 테두리 없는 반투명 창에 색조와 투명도 슬라이더가 있어요. 유리는 앱이 직접 그려서 어느 데스크톱에서나 똑같이 보여요.
- **작고 빨라요.** 웹 엔진도 JavaScript도 없어요.
- **파일은 평범한 그대로.** Calc는 QCalc의 JSON과 CSV를 읽고 쓰고, Memo는 메모 하나를 보통 `.md` 파일 하나로 둬요.
- **한국어와 영어.** 시스템을 따르거나 설정에서 골라요.

## 앱

| 앱 | 실행 파일 | 하는 일 | 상태 |
|---|---|---|---|
| [Glasslet Calc](crates/glasslet-calc/README-ko.md) | `glasslet-calc` | [QCalc](https://github.com/from104/qcalc)의 후속작. 계산·단위·환율·진법·수식 다섯 계산기, 64자리 정밀도, 기록 | 동작함, QCalc 0.13.7 기능 전부 |
| [Glasslet Memo](crates/glasslet-memo/README-ko.md) | `glasslet-memo` | 바탕화면의 유리 스티커 메모. md 파일로 저장하고 목록·보드·공유·휴지통이 있어요 | 첫 버전, 0.3.0에 포함 |
| [glasslet-cli](crates/glasslet-cli/README-ko.md) | `glasslet-cli` | 스크립트용 명령줄 도구 하나에 앱마다 하위 명령 | `calc`, `clock`, `day`, `todo` 동작. `memo`는 아직 `sync`와 `board`만 |
| [Glasslet Clock](crates/glasslet-clock/README-ko.md) | `glasslet-clock` | 트레이에 사는 유리 아날로그 시계. 알람(음력도), 타이머, 스톱워치 | 첫 버전, 0.3.0에 포함 |
| [Glasslet Day](crates/glasslet-day/README-ko.md) | `glasslet-day` | 구글 캘린더와 같은 키·마우스로 쓰는 달력. 일·4일·주·월·목록 보기, 음력, 구글 캘린더나 CalDAV와 양방향 동기화 | 첫 버전, 0.4.0에 포함 |
| [Glasslet Todo](crates/glasslet-todo/README-ko.md) | `glasslet-todo` | 구글 태스크와 같은 키·마우스로 쓰는 할 일 목록. 목록, 하위 할 일, 마감일, 구글 태스크와 양방향 동기화 | 첫 버전, 0.4.0에 포함 |

## 빌드와 실행

Rust 1.88 이상이 필요해요. Linux 앱은 Qt 6를 쓰니까 Qt 6와 fontconfig, freetype, xkbcommon, OpenGL, OpenSSL 개발 헤더도 필요해요(Debian/Ubuntu: `qt6-base-dev qmake6 libfontconfig-dev libfreetype-dev libxkbcommon-dev libgl-dev libssl-dev`).

워크스페이스에 프로그램이 여럿이라 `-p`로 실행할 것을 골라요:

```sh
cargo run --profile fast -p glasslet-calc    # 평소 실행: 고치면 몇 초 만에 다시 빌드
cargo run --profile fast -p glasslet-memo
cargo run --profile fast -p glasslet-clock
cargo run --profile fast -p glasslet-day
cargo run --profile fast -p glasslet-todo
cargo run --profile fast -p glasslet-cli -- calc "2^64+1"
```

`fast` 프로필은 최적화는 하되 전체 LTO를 건너뛰고, `target/fast/`에 빌드해요. 패키지에 들어가는 작은 실행 파일은 `release` 프로필로 만들어요:

```sh
cargo build --release      # 모든 앱, target/release/
cargo test                 # 모든 crate
```

코드 구조, 규칙, 헤드리스 화면에서 확인하는 법은 [DEVELOP-ko.md](DEVELOP-ko.md)를 보세요.

## 저장 위치

| 무엇 | Linux | Windows | macOS |
|---|---|---|---|
| 설정 (앱마다 폴더: `calc/`, `memo/` …) | `~/.config/glasslet/` | `%APPDATA%\glasslet\` | `~/Library/Application Support/glasslet/` |
| Memo의 메모 (md 파일) | `~/.local/share/glasslet/memo/` | `%APPDATA%\glasslet\memo\` | `~/Library/Application Support/glasslet/memo/` |
| Day의 일정(.ics 파일)과 Todo의 할 일 | `~/.local/share/glasslet/day/`, `…/todo/` | `%APPDATA%\glasslet\day\`, `…\todo\` | `~/Library/Application Support/glasslet/day/`, `…/todo/` |
| 오류 로그 (`<앱>.log`) | `~/.local/state/glasslet/logs/` | `%LOCALAPPDATA%\glasslet\logs\` | `~/Library/Logs/glasslet/` |

`GLASSLET_CONFIG_DIR`로 설정 폴더를 옮기고 `GLASSLET_MEMO_DIR`, `GLASSLET_DAY_DIR`, `GLASSLET_TODO_DIR`(또는 각 앱 설정)로 그 앱의 데이터를 옮겨요. 구글 로그인과 CalDAV 비밀번호는 시스템 키체인에 두고 이 폴더에는 남기지 않아요.

## 패키지

GitHub 릴리스마다 형식별로 Suite 전체가 든 패키지 하나가 있어요: deb와 rpm(`glasslet-suite`), Flatpak, Snap, Windows MSI. 스토어는 없고, Clock이 하루 한 번 새 릴리스를 확인해서 MSI, deb, rpm은 그 자리에서 올려요. macOS는 Calc만 든 dmg예요. `packaging/build.sh <대상>`으로 직접 만들 수도 있어요. [DEVELOP-ko.md](DEVELOP-ko.md#패키지)와 [PACKAGING-PLAN.md](docs/PACKAGING-PLAN.md)를 보세요.

```sh
sudo apt install ./glasslet-suite_0.4.0_amd64.deb
sudo dnf install ./glasslet-suite-0.4.0-1.x86_64.rpm
flatpak install --user GlassletSuite-0.4.0-x86_64.flatpak
sudo snap install --dangerous glasslet_0.4.0_amd64.snap   # 명령: glasslet.calc, glasslet.memo …
```

Flatpak은 `--user`나 시스템 중 한 곳에만 까세요. 둘 다 있으면 Flatpak은 `--user` 쪽을 실행하고 메뉴 아이콘도 그쪽이 이겨서, 거기 남은 옛 판이 새로 깐 시스템 판을 가려요. `flatpak list --app`으로 둘 다 보이면 `flatpak uninstall --user io.github.from104.glasslet`로 사용자 쪽을 지우세요(메모와 설정은 남아요).

설정과 메모는 패키지마다 따로 있어요. Flatpak과 Snap이 앱 폴더를 자기 상자 안으로 옮기기 때문이에요. deb·rpm은 `~/.config/glasslet`과 `~/.local/share/glasslet`, Flatpak은 `~/.var/app/io.github.from104.glasslet/config/glasslet`과 `…/data/glasslet`, Snap은 `~/snap/glasslet/current/.config/glasslet`과 `…/.local/share/glasslet`을 써요. 한 컴퓨터에서는 패키지 하나만 쓰세요. 옮길 때는 양쪽에서 구글 동기화를 켜거나, 앱을 다 닫고 폴더를 복사하면 돼요.

Calc, Memo, Clock, Day, Todo는 Android에서도 앱 하나씩으로 빌드돼요([MOBILE-BUILD.md](docs/MOBILE-BUILD.md)). 릴리스에 APK는 아직 없고 스토어에도 없어요.

패키지에는 서명이 없어요. Windows에서는 처음에 SmartScreen이 '알 수 없는 게시자' 경고를 띄워요. *추가 정보*를 누른 뒤 *실행*을 고르세요.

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

Suite가 무엇을 지키고 모든 앱이 어떤 규칙을 따르는지는 [docs/PHILOSOPHY.md](docs/PHILOSOPHY.md)에 적었어요. 설계, 계획, 검토 문서는 [docs/](docs/README.md)에 있어요. 바뀐 점은 [CHANGELOG-ko.md](CHANGELOG-ko.md)에, 계획은 [ROADMAP.md](ROADMAP.md)에 있어요.

## 기여하기

번역, 접근성, 버그 신고는 [CONTRIBUTING-ko.md](CONTRIBUTING-ko.md)를, 빌드와 코드 구조는 [DEVELOP-ko.md](DEVELOP-ko.md)를 보세요.

## 라이선스

Glasslet 코드는 [MIT](LICENSE) 라이선스예요. 앱은 [Slint](https://slint.dev)를 [Royalty-free License 2.0](https://github.com/slint-ui/slint/blob/master/LICENSES/LicenseRef-Slint-Royalty-free-2.0.md)으로 써요. 그래서 앱마다 자기를 소개하는 곳(Calc는 정보 화면, 나머지 앱은 설정 맨 아래)에 "Made with Slint"를 보여 주고, 아래에 배지를 달았어요. 다른 사람이 만든 글꼴, 아이콘, 데이터, 크레이트는 각자의 라이선스를 따라요. [docs/LICENSES.md](docs/LICENSES.md)와 모든 패키지에 들어가는 [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt)를 보세요.

[![#MadeWithSlint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png "#MadeWithSlint")](https://slint.dev)
