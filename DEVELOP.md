# Glasslet 개발 가이드

[English](DEVELOP-en.md)

## 기술 스택

### 코어
- **Rust** 2024 에디션, Rust 1.95 이상
- **Slint 1.19**: 화면. winit 백엔드. 테두리 없는 창을 정말로 비쳐 보이게(알파) 하려고 FemtoVG(OpenGL) 렌더러를 먼저 쓰고, 안 되면 소프트웨어 렌더러로 돌아간다.

### 주요 크레이트
| 크레이트 | 쓰는 곳 |
|---|---|
| `bigdecimal` | 모든 숫자를 64자리 십진수로 |
| `arboard` | 클립보드 (Wayland data-control, X11) |
| `ureq` + `native-tls` | 환율을 HTTPS로 받기, 시스템 TLS 사용 (rustls보다 작음) |
| `x11rb`, `raw-window-handle` | X11에서 KDE 흐림 요청 |
| `libc` | 기록 시간을 로컬 시간으로 (Unix) |

웹 엔진, 자바스크립트, 비동기 런타임은 없다. 환율 받기는 보통 스레드에서 돈다.

## 시작하기

```sh
cargo run -p glasslet-calc                 # 디버그 빌드 (앱 이름 지정: -p glasslet-memo, -p glasslet-cli)
cargo run --profile fast -p glasslet-calc  # 최적화, 몇 초 만에 다시 빌드 (target/fast/)
cargo test             # 엔진, 키 배치, 번역, 숫자 형식 테스트
cargo clippy --all-targets
cargo build --release  # 모든 앱, target/release/ (glasslet-calc, glasslet-memo, glasslet-cli)
```

Linux에서는 fontconfig, freetype, xkbcommon, OpenGL 개발 헤더가 필요해요(Debian/Ubuntu: `libfontconfig-dev libfreetype-dev libxkbcommon-dev libgl-dev`).

### 환경 변수
| 변수 | 효과 |
|---|---|
| `GLASSLET_CONFIG_DIR` | 스위트의 설정 루트 (기본 `~/.config/glasslet`). Calc는 그 안의 `calc/`에 설정, 기록, 환율을 저장 |
| `GLASSLET_WAYLAND=1` | XWayland 대신 Wayland로 바로 실행 |
| `GLASSLET_DEBUG_KEYS=1` | 앱이 받는 키 글자를 모두 출력 |
| `SLINT_BACKEND` | Slint 백엔드 강제 지정, 예: `winit-software` |

## 프로젝트 구조

```
crates/
  glasslet-calc-core/       엔진: UI 의존성 없음, 단위 테스트
    src/lib.rs              Calculator: 입력, 연산자, 메모리, 기록
    src/keys.rs             키패드 데이터 표(모드별 기본·시프트 층)와 키 id
    src/formula.rs          수식 파서와 계산기 (mathjs 없이)
    src/math.rs             64자리 십진수 초월함수
    src/radix.rs            진법, 워드 크기, 비트 연산
    src/units/              단위 표(QCalc에서 생성)와 변환
    src/currency/           통화 표, 내장 환율, 환율 합치기
    src/format.rs           숫자 형식과 Prefs (QCalc 설정 JSON + "glasslet" 확장)
    src/history.rs          기록 CSV (QCalc 열 + expression)
    src/i18n/               strings.tsv(화면 문구), names.tsv(단위·통화 이름), t()/tf()
    tests/shift_layer.rs    키 입력 → 결과(사칙·메모리·기록 되돌리기) 테스트
  glasslet-calc/            Glasslet Calc 앱 (실행파일 glasslet-calc)
    src/main.rs             연결부: 키 id → 엔진, 엔진 상태 → 화면, 파일, 클립보드,
                            토스트, 메뉴
    ui/app.slint            AppWindow와 CalcFace (결과 칸, 키패드, 계산기의 겹쳐 뜨는 것들)
    ui/parts.slint          Txt(계산기 문구), 구조체, GlassKey
    ui/history.slint        기록 화면
    ui/fonts/               Glasslet LCD (결과 숫자; DSEG, OFL 1.1, tools/fonts/make-lcd.py)
    docs/                   도움말과 팁 (한국어, 영어), 빌드에 포함
  glasslet-cli/             Glasslet Suite CLI (실행파일 glasslet-cli, UI 의존성 없음)
    src/main.rs             앱별 하위 명령 분기, 전역 옵션(`--json`, `--config-dir`), 종료 코드
    src/cli.rs              공통 옵션 파싱, stdin, JSON 출력, Windows UTF-8 콘솔
    src/calc.rs             `calc` 하위 명령 (수식, 단위, 환율, 진법, 기록·휴지통, 메모리)
    src/clock.rs            `clock` 하위 명령 (시각, 음력, 알람, 타이머, 스톱워치, 알림)
    tests/cli.rs            CLI 통합 테스트
  glasslet-memo-core/       Memo 로직, UI 없음: 폴더 속 md 파일, 보드, 검색, 휴지통
    src/store.rs            데이터 폴더 (보드는 폴더, 메모는 .md 파일)
    src/board.rs            보드의 카드 배치 (.glasslet/board.json)
    src/md.rs               줄 단위 md 렌더
    src/search.rs           글자 일부, 초성, 작은 오타
    src/prefs.rs            설정과 창 위치 (memo/settings.json)
  glasslet-memo/            앱 Glasslet Memo (실행파일 glasslet-memo)
    src/main.rs             연결: 창, 목록, 보드, 휴지통, 트레이, 키
    ui/                     메모 창, 목록, 보드 (Slint)
  glasslet-cal-core/        공용 달력, UI 없음: 음력(1900~2050), 공휴일, 반복 규칙
  glasslet-clock-core/      Clock 로직, UI 없음: 알람, 타이머, 스톱워치, 알림, 파일
  glasslet-clock/           앱 Glasslet Clock (실행파일 glasslet-clock)
    src/main.rs             연결: 창, 트레이, 울림, 키
    src/ring.rs, sound.rs   울림 창과 알람 소리
    src/update.rs           하루 한 번 업데이트 확인과 그 대화상자
    ui/                     시계판, 탭, 시트 (Slint)
  glasslet-shell/           스위트 앱 모두가 쓰는 부분, Slint 마크업 없음
  glasslet-num/             숫자 변환(`to_int` 포화, `to_index`, `to_f32`, `to_f64`). `as` 대신 쓴다
    src/lib.rs              디스플레이 서버 선택(XWayland), open_url
    src/window.rs           KDE 블러, X11 화면 유지, 크기 제한, 위치, Windows 실시간 크기 조절
    src/drag.rs             테두리 없는 창을 유리를 끌어 옮기기
    src/paths.rs            설정 루트와 앱 폴더(calc/, memo/), 0.2 파일 복사, 원자적 저장
    src/pick.rs             시스템 폴더 선택 창(XDG 포털, kdialog·zenity, Windows 셸)
    src/time.rs             시간 crate 없는 로컬 시간
    src/instance.rs         앱마다 하나만 실행, 다른 프로세스가 쓰는 수신함
    src/reminders.rs        Memo가 쓰고 Clock이 울리는 알림 폴더
    src/desktop.rs          버튼 있는 시스템 알림, 트레이 호스트 유무 (D-Bus)
    src/look.rs             앱별 라이트·다크, 바탕화면의 동작 줄이기
    src/tint.rs             공용 틴트 여섯 가지와 옛 틴트 이름
    src/update.rs           릴리스 확인, SHA-256, 업데이트 설치 (`update` 기능, Clock만)
  glasslet-ui/              공용 글래스 UI, "@glasslet-ui/…"로 가져옴
    ui/shell.slint          GlassPanel, TitleBar, WindowMenu, PopupMenu, GlassBar, TintList,
                            ConfirmDialog, KeyTooltip, ToastStack, Picker, 버튼, MoveHandle
    ui/base.slint           UiTxt(창 껍데기 문구), Tip, Tint, Tints, PickItem, Motion, Ease
    ui/pages.slint          설정·도움말·정보 화면, Icon, IconButton
    ui/icons.slint          Material 아이콘 경로
    ui/glass.slint          ColourBar, SearchField
    ui/time.slint           ClockFace, Ring, TimeKeypad, Chip, Switch
docs/                       설계 메모, 이식 계획, 헤드리스 sway 설정
tools/vp/                   헤드리스 테스트에서 클릭하는 가상 마우스
```

## 짜임새

- **엔진이 정하고 화면은 보여 준다.** 모든 규칙은 `glasslet-calc-core`에 있다. Slint 화면은 상태를 보여 주고 키 id(`"add"`, `"ms"`, `"page:settings"`, `"rec-del:12"` …)만 보낸다.
- **들어오는 길은 하나.** 키, 버튼, 메뉴 항목, 키보드가 모두 `main.rs`의 `press(app, ui, id)`로 들어간다. 이 함수가 `App` 상태를 바꾸고 알림이나 오류를 돌려준다.
- **나가는 길도 하나.** `refresh(ui, app, error, notice)`가 상태 전체를 화면에 쓴다: 결과 칸, 키, 기록, 화면. 오류와 알림은 토스트가 된다.
- **키는 데이터.** 키패드는 `keys.rs`의 `KeyDef { id, label, spoken, kind, keys }` 표다. 모드마다 기본 층과 시프트 층이 있고, 키보드 배치, 마우스 올림 툴팁, 길게 누르기가 다 같은 표에서 나온다.
- **겹쳐 뜨는 것은 AppWindow에.** 토스트(`toast()`), 팝업 메뉴(`MenuEntry`), 예/아니오 대화상자(`show_confirm`), 팁 창, 모든 툴팁(`Tip` 전역)을 맨 위에 그려 아무것도 가리지 않는다.

## 규칙

1. **로직은 `glasslet-calc-core`에만**, 단위 테스트와 함께.
2. **QCalc가 기준.** `~/work/qcalc/src/core/calculator`와 그 테스트에서 동작을 옮긴다. QCalc에 버그가 있으면 여기서 고치고 `ROADMAP.md`의 "QCalc에서 이어받은 후속 과제"에 적고 테스트를 더한다.
3. **유리는 그린다.** 반투명 채우기, 그러데이션, 빛 점을 쓴다. 컴포지터 흐림에 기대지 않는다.
4. **크기가 중요하다.** 의존성, 글꼴, 데이터를 더하면 `target/release/glasslet-calc` 크기를 확인한다.
5. **키는 되도록 한 글자.** 장애가 있는 사람이 쓰는 앱이므로 조합키는 피한다.
6. **보이는 문구는 모두 `t()`를 거치고** `strings.tsv`에 한국어 줄이 있어야 한다.
7. **경고는 0.** 어느 대상에서도 rustc·clippy·Cargo·Slint 경고가 없어야 한다. 원인을 고치고 `#[allow]`·`-A`·린트 설정으로 덮지 않는다. 커밋 전마다 확인한다(「경고」 절).

## 자주 하는 일

### 키 더하기
1. `keys.rs`에서 그 모드 표에 `k(id, label, spoken, kind, &[keys])`를 더한다(기본 층이나 시프트 층, 같은 자리).
2. id를 `keys::press`(엔진 키)나 `main.rs`의 `press`(앱 키)에서 처리한다.
3. 읽어 줄 이름을 `strings.tsv`에 더한다.
4. `src/keys.rs`의 `keyboard` 테스트에 키보드 글자를 더한다. 계산하는 키면 `tests/shift_layer.rs`의 표에도 결과를 더한다.

### 설정 더하기
1. `format.rs`의 `Prefs`에 필드를 더하고, 기본값, JSON 읽기(`merge_json`)와 쓰기(`to_json`)를 넣는다. QCalc에 있는 설정은 QCalc 자리에, Glasslet만의 설정은 `"glasslet"` 아래에 둔다.
2. `main.rs`의 `setting_rows`에 줄을, `setting`에 동작을 더한다.

### 문구 더하기
`crates/glasslet-calc-core/src/i18n/strings.tsv`에 한 줄을 더한다: 영어 문구, 탭, 한국어 문구, 그리고 다른 언어 8개를 위한 탭 8개. `{}`는 값 자리다. 토스트 안의 줄바꿈은 `\n`으로 쓴다. 한국어가 빠진 줄이 있으면 `tables_are_complete` 테스트가 실패한다.

### CLI 바꾼 뒤
`glasslet-cli`의 명령이나 도움말을 바꾸면 `tools/agent-skill/gen.sh`로 에이전트 스킬의 `skills/glasslet/references/`를 다시 만든다. `--check`는 비교만 한다. 새 명령의 쓰임과 주의점은 `skills/glasslet/SKILL.md`에 손으로 더한다(`skills/README.md`).

## 데스크톱을 건드리지 않고 화면 확인하기

헤드리스 sway는 모니터 없이 앱을 띄우고, 화면 캡처 허락도 필요 없다:

```sh
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 env -u DISPLAY sway -c docs/sway-headless.conf &
export WAYLAND_DISPLAY=wayland-1          # $XDG_RUNTIME_DIR에 새로 생긴 소켓
GLASSLET_CONFIG_DIR=/tmp/gl-test env -u DISPLAY target/release/glasslet-calc &
wtype -k Delete '12*3' -k Return          # wtype은 한 번에; 호출마다 첫 키가 빠짐
grim shot.png
```

- **Ctrl, Alt:** `wtype -M ctrl`은 `OsModifiers`가 연결된 앱(Calc, Memo)에서만 먹는다. 그 밖에서는 키를 직접 누른다: `wtype -k Delete -P Control_L -k f -p Control_L`.
- **클릭:** `tools/vp/build.sh`로 만든 뒤 `tools/vp/vp 420 720 m 200 170 d 272 s 80 u 272`(출력 크기, 이동, 버튼 누름/뗌; 272 왼쪽, 273 오른쪽; `s`는 ms 대기). 출력 크기는 `swaymsg -t get_outputs`로 본다.
- **창 크기:** `swaymsg output HEADLESS-1 resolution 900x720`, `swaymsg '[app_id="io.github.from104.glasslet"] resize set 860 690'`.
- 테스트가 내 기록을 건드리지 않게 임시 `GLASSLET_CONFIG_DIR`을 쓰고, 프로세스는 PID로 끈다.

## 패키지

`packaging/build.sh <대상>`이 `dist/`에 패키지를 만든다. `v*` 태그를 올리면 `.github/workflows/release.yml`이 CI에서 전부 빌드해서 GitHub 릴리스에 붙인다.

| 대상 | 도구 | 참고 |
|---|---|---|
| `deb` | `dpkg-deb` | `glasslet-suite`. Linux 바이너리는 지원할 가장 오래된 배포판에서 빌드 (CI: Ubuntu 22.04). `BIN_DIR=`이면 빌드된 바이너리를 씀 |
| `rpm` | `rpmbuild` | `glasslet-suite` |
| `flatpak` | `flatpak-builder`, KDE 6.10 런타임·SDK·`rust-stable` 확장 | `io.github.from104.glasslet`, 다섯 앱과 CLI, 소스에서 빌드 (`packaging/flatpak/`) |
| `msi` | Windows에서 릴리스 빌드 뒤 WiX 4+ (`dotnet tool install --global wix`, `WixToolset.UI.wixext`) | `packaging/windows/glasslet-suite.wxs`, UpgradeCode(0.2의 것)는 바꾸지 말 것 |
| `sums` | `sha256sum` | `dist/`의 `SHA256SUMS`. 업데이트 확인에 필요 |
| macOS dmg | macOS에서 `packaging/macos/make-dmg.sh` | Calc만, 릴리스에는 없음 |

파일 이름은 고정이다(`glasslet-suite_<v>_amd64.deb`, `GlassletSuite-<v>-x86_64.msi` …). 업데이트 확인(`glasslet-shell::update`)이 릴리스에서 이 이름을 찾는다. 패키지마다 어떻게 설치됐는지 적은 표시 파일을 남긴다(`/usr/share/glasslet/package`, 실행 파일 옆 `package.txt`). 표시가 없는 사본(zip, 소스 빌드)은 새 릴리스를 알리기만 하고 업데이트하지 않는다.

Windows(MSVC) 실행 파일은 C 런타임을 안에 넣는다(`.cargo/config.toml`의 `crt-static`). `VCRUNTIME140.dll`은 새 Windows에 없으므로 `packaging/build.sh msi`는 이 DLL을 찾는 실행 파일을 거부한다. 설치 시험은 재배포 패키지가 없는 깨끗한 Windows에서 한다.

Linux에서 Windows 빌드: `cargo build --release --target x86_64-pc-windows-gnu` (mingw-w64). 아이콘(`packaging/icons/`, `glasslet.svg`에서 만듦)은 모든 패키지에, 그리고 `build.rs`를 거쳐 `glasslet.exe`에 들어간다. Android APK는 아래 릴리스 절차의 `release-apks.sh`로 만든다(docs/MOBILE-BUILD.md).

### 릴리스

릴리스에 싣는 패키지: deb, rpm, Flatpak, MSI, 앱별 Android APK 다섯 개. Snap과 macOS dmg는 없다. 아래를 순서대로 하고 한 단계라도 빠지면 태그를 만들지 않는다.

1. **경고와 테스트.** `tools/warnings.sh`가 `warnings: 0`(아래 "경고"), `cargo test --workspace` 통과.
2. **버전.** 루트와 `mobile/{calc,memo,clock,day,todo}/rust`의 `Cargo.toml` `version`과 각 `Cargo.lock`(`cargo update -w --offline`, `mobile/shared/rust`의 것도. 빠지면 CI의 `cargo deny`가 실패), 같은 다섯 앱 `android/app/build.gradle`의 `versionName`과 `versionCode`(1 올림), 모든 `packaging/*.metainfo.xml`에 `<release>`, `glasslet-suite.wxs`·`release-apks.sh` 주석의 예. `tools/licenses/gen.sh`로 `THIRD-PARTY-LICENSES.txt`를 다시 만든다.
3. **문서.** 두 changelog의 `[Unreleased]`를 `## [X.Y.Z] 날짜` 아래로 옮기고 확인 환경과 미확인을 적는다. 릴리스 노트는 `CHANGELOG.md`의 그 절에서 나온다. README의 패키지 파일 이름, ROADMAP. 날짜가 밀리면 changelog와 metainfo 날짜를 함께 고친다.
4. **비밀.** 저장소 시크릿 `GLASSLET_GOOGLE_CLIENT_JSON`(`gh secret list`). 없으면 release.yml이 멈춘다. APK를 만드는 기기에는 `.secrets/google-client.json`(또는 `GLASSLET_GOOGLE_CLIENT`)이 있어야 한다. 없으면 APK가 구글 클라이언트 없이 조용히 빌드된다([GOOGLE-SIGN-IN.md](docs/GOOGLE-SIGN-IN.md)).
5. **시험 빌드.** release.yml을 손으로 실행(`gh workflow run release.yml --ref devel`). 패키지는 그 실행의 artifact로만 남고 릴리스는 생기지 않는다. 8의 태그가 같은 커밋을 가리키면 이 패키지가 그대로 릴리스에 실린다. APK는 릴리스 키가 있는 기기에서 `sh mobile/<앱>/build.sh`.
6. **설치 시험.** 5의 패키지와 APK, 직전 릴리스의 패키지를 폴더 하나씩에 모아 릴리스 테스트 슈트를 돌린다: `tools/e2e/suite.sh NEW OLD OUT`([REAL-DEVICE-TEST.md](docs/REAL-DEVICE-TEST.md)). deb, rpm, Flatpak, MSI, APK의 새 설치와 업그레이드 열 가지이며 개별 스크립트는 [E2E-TEST.md](docs/E2E-TEST.md)에 있다. 패키지마다 버전과 내장 구글 클라이언트(바이너리 안의 `client_id`)도 본다. 코드가 바뀌면 5부터 다시 한다. CI 초록만으로 넘기지 않는다.
7. **구글 로그인.** 설치한 패키지에서 실제 계정으로 로그인과 동기화 한 번. 계정 주인이 직접 한다. 시험 세션은 로그인과 동기화를 누르지 않는다.
8. **태그와 게시.** 승인을 받은 뒤 `vX.Y.Z` 태그를 push한다. release.yml이 같은 커밋의 시험 빌드(5) 패키지로 릴리스 초안을 만들고, 그런 실행이 없으면 새로 빌드한다. 릴리스 키가 있는 기기에서 `packaging/android/release-apks.sh vX.Y.Z`(6에서 시험한 APK면 `--no-build`): 키·버전 확인, APK와 `SHA256SUMS` 줄 추가, 릴리스 게시. 게시 뒤 릴리스 자산 목록과 `SHA256SUMS`를 확인한다.
9. **한 줄 설치.** `tools/install/install.sh`·`install.ps1`은 최신 릴리스를 스스로 찾으므로 고칠 것이 없다. 깨끗한 컨테이너에서 `curl -fsSL https://glasslet.atit.app/install.sh | sh`로 새 판이 깔리는지 본다. 스킬이 바뀌었으면 `tools/install/pin-skill.sh vX.Y.Z`로 `skill.sh`·`skill.ps1`의 핀과 해시를 갈고 커밋한다. 네 스크립트를 glasslet.atit.app 사이트의 `public/`에 복사해 배포한다(`npx wrangler deploy`).

## 파일과 호환성

| 파일 | 형식 |
|---|---|
| `settings.json` | QCalc 설정 내보내기 모양, Glasslet만의 값은 `"glasslet"` 아래 |
| `history.csv` | QCalc CSV 열 + 수식 기록용 `expression` |
| `rates.json` | 마지막으로 받은 환율과 받은 시각 |

가져오기는 QCalc나 Glasslet의 CSV·JSON을 글자로, 경로로, 파일 관리자에서 복사한 `file://` 주소로 받는다.

## 경고

빌드에는 경고가 하나도 없다: rustc, clippy, Cargo 매니페스트 린트, Slint 컴파일러 모두, Linux(Qt)와 Windows check(`--target x86_64-pc-windows-gnu`), 안드로이드 작업 공간 하나하나(`mobile/*/rust`)에서. 이대로 지키고, `#[allow]`로 덮지 말고 원인을 고친다.

- 앱 하나씩도 본다(`cargo check -p glasslet-day --all-targets`): `--workspace`는 기능(feature)을 합치므로 앱 단독 빌드의 경고를 가릴 수 있다.
- clippy는 `pedantic`까지 켠다(루트 `Cargo.toml`의 `[workspace.lints]`, 안드로이드 매니페스트마다 같은 설정). 숫자 `as` 변환은 `glasslet-num`으로 쓴다. 저장 파일의 키는 필드 이름과 따로 적으므로 설정 구조체를 묶어도 형식은 그대로다.
- 안드로이드: `mobile/<앱>/rust`에서 `cargo ndk -t arm64-v8a -P 30 check --all-targets`(와 `clippy`). `build.sh`처럼 `JAVA_HOME`(21)과 `ANDROID_JAR`, `ANDROID_BUILD_TOOLS_VERSION`이 있어야 하고, `cargo ndk`는 `--message-format`을 받지 않는다.
- `glasslet-ui`는 빌드 스크립트가 `ui_dir()`을 부르는 **build-dependency**다. Cargo의 `unused_dependencies` 린트는 `links`/`DEP_*` 변수 읽기를 못 보므로, 예전 방식은 안 쓰는 의존성으로 잡혔다.
- 고친 코드는 모든 대상에서 빌드돼야 한다: 안드로이드와 함께 쓰는 코드는 폰 대역 타입(`mobile/shared/rust/src/desktop.rs`, Calc `platform.rs`의 `Clipboard`)을 본다. 필드가 있는 타입의 대역은 중괄호 구조체(`pub struct Mover {}`)라서 `Mover::default()`가 양쪽에서 맞다. 안드로이드에서 `clippy --fix`가 이것을 단위 구조체로 바꿔 Windows 빌드를 깬 적이 있다.
- 알려진 clippy 오탐: 안드로이드에서만 `missing_const_for_thread_local`이 이미 `const { … }`인 `thread_local!` 블록에 뜬다(Calc, Day, Clock, Todo). 우리 코드 문제가 아니니 두고, `allow`로 덮지 않는다.
- Slint의 폐기 예고(`viewport-y` → `content-y` 등)나 바인딩 루프 경고는 빌드 스크립트가 `warning: <crate>@<버전>: …`로 찍는다.

의존성을 더하거나 올린 뒤에는 `tools/deny.sh`(cargo-deny, `deny.toml`)로 보안 권고·라이선스·출처를 확인한다. 데스크톱 작업 공간과 안드로이드 앱의 잠금 파일을 모두 본다. 허용 라이선스 목록은 `about.toml`과 같게 둔다.

## HTTPS 루트 인증서

데스크톱의 HTTPS 클라이언트(`glasslet-google`의 구글 로그인·동기화, Calc 환율, CLI 환율, `glasslet-shell` 업데이트 확인)는 모두 시스템 TLS(`TlsProvider::NativeTls`)에 **`RootCerts::PlatformVerifier`** 를 붙인 ureq를 쓴다. 그래야 시스템의 루트 인증서를 믿는다.

- ureq의 기본값 `RootCerts::WebPki`는 native-tls에서 시스템 루트를 끄고 번들 사본만 믿는다. Windows의 Schannel은 Windows 저장소의 루트까지 체인을 만들고, native-tls는 그 인증서가 우리 목록에 바이트 그대로 있기를 요구한다. 구글 체인이 맞지 않아 0.4.0 시험판에서 모든 로그인이 "native-tls: unable to find any user-specified roots in the final cert chain"으로 실패했다(환율·업데이트 확인도 조용히 같은 이유로 실패). Linux·macOS는 통과하므로 Windows에서 돌려야만 보인다.
- manifest는 `ureq/native-tls-no-default`를 써서 번들 루트를 빼 둔다(더 작다). `PlatformVerifier`를 빠뜨린 클라이언트는 모든 플랫폼에서 첫 핸드셰이크 때 panic하고, `glasslet-google`의 `tls_setup_reaches_a_handshake` 테스트가 이를 오프라인에서 잡는다.
- Android는 번들 웹 루트를 쓰는 rustls(`tls-rustls`)다. 링크할 시스템 저장소가 없고 rustls는 루트를 키로 맞추므로 위 문제가 없다. rustls에 `PlatformVerifier`를 넣지 말 것: ureq의 `platform-verifier` 기능 없이는 panic한다.
- 2026-12-08 win11 VM에서 확인: 옛 설정은 오류를 재현했고 새 설정은 구글에 닿았다.

## 시험용 비밀과 /tmp

시험 실행(`GLASSLET_CONFIG_DIR` 등)은 로그인 토큰을 키체인이 아니라 `<그 폴더>/secrets/`에 파일로 둔다(`glasslet_shell::secrets`). systemd 258 이상의 Ubuntu에서 `/tmp`는 tmpfs이고, logind가 **사용자마다 크기의 80% 할당량**을 건다(`usrquota`). `/tmp`의 빌드나 시험 폴더가 이 한도를 넘으면 거기 쓰는 모든 쓰기가 "Disk quota exceeded (os error 122)"로 실패하고, 시험 실행의 로그인이 "keychain: Disk quota exceeded"로 실패했다(2026-12-09). 키체인 문제가 아니었다. 이제 오류가 시험용 비밀 폴더를 가리키고, 실패한 저장은 빈 파일을 남기지 않는다. `/tmp`를 비우거나 시험 폴더를 `~` 아래에 둘 것. 할당량은 `quotactl_fd`(있으면 `quota -vs`)로 본다.

## 주의사항

- **Wayland:** Wayland에는 "항상 위" 요청이 없어서 XWayland로 시작하고, `Xft.dpi`로 배율을 맞춘다(GNOME 글자 배율은 다시 뺀다).
- **창 뒤 흐림:** KDE에서만 된다(X11 요청). GNOME은 Shell 확장이 필요하다. `ROADMAP.md` 참고.
- **화면 낭독기:** AccessKit은 화면 낭독기가 켜져 있을 때만(`org.a11y.Status IsEnabled`) AT-SPI에 붙는다.
