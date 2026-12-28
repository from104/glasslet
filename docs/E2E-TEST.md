# 실기 시험 절차

설치한 패키지를 사람이 쓰듯 키·마우스·터치로 움직이고 화면·접근성 트리·데이터 파일로 결과를 확인한다. 단위 시험(`cargo test`)과 따로 돈다. 스크립트는 `tools/e2e/`에 있다. 결과는 `target-audit/`(git 제외) 아래에 둔다.

## 원칙

- 실제 데스크톱 세션, 실제 입력기(unim), 실제 사용자 데이터에 닿지 않는다. Linux는 컨테이너 안에서만, Android는 에뮬레이터에서만, Windows는 VM에서만 돈다.
- 모든 실행은 빈 `GLASSLET_CONFIG_DIR`·`STATE_DIR`·`DATA_DIR`·`MEMO_DIR`·`SECRETS_DIR`를 쓴다. `glasslet-cli`도 같다.
- 입력하는 글은 `[TEST]`로 시작한다(Android는 아래 「Android」 참고). 구글 로그인·동기화는 누르지 않는다.
- 발견한 것은 고치지 않고 목록에 모은다. 일괄 수정 뒤 같은 스크립트로 다시 돌린다.
- PASS만 보지 않는다. `shots/`의 화면을 사람이 본다. 문구, 잘림, 겹침은 스크립트가 잡지 못한다.

## 빌드

시험할 커밋을 정하고 해시를 이름에 붙인다.

```sh
H=$(git rev-parse --short HEAD)
cargo build --release --locked
mkdir -p target-audit/bin-$H && cp target/release/glasslet-{calc,memo,clock,day,todo,cli} target-audit/bin-$H/
BIN_DIR=$PWD/target-audit/bin-$H packaging/build.sh deb
# rpm: rpmbuild가 없는 Ubuntu에서는 Fedora 컨테이너 안에서 만든다
docker run --rm -v $PWD:/src fedora:44 sh -c "dnf -y -q install rpm-build && useradd -u 1000 b && su b -c 'cd /src && BIN_DIR=/src/target-audit/bin-$H packaging/build.sh rpm'"
mkdir -p target-audit/pkg-$H && mv dist/glasslet-suite_*_amd64.deb dist/glasslet-suite-*.rpm target-audit/pkg-$H/
for a in calc memo clock day todo; do (cd mobile/$a && sh build.sh); done   # APK
```

`packaging/build.sh`는 `dist/`에 쓰므로 릴리스 때 받은 같은 이름의 파일을 덮는다. 시험 패키지는 바로 `target-audit/`로 옮긴다.

## Linux

`tools/e2e/linux/run.sh DISTRO PACKAGE OUT [시나리오...]`

- 새 컨테이너(`Dockerfile.ubuntu`: Ubuntu 26.04, `Dockerfile.fedora`: Fedora 44)에 패키지를 `apt`/`dnf`로 설치한다. 의존성은 패키지의 Depends/Requires가 끌어온다.
- 설치가 끝나면 네트워크를 끊고 일반 사용자로 `inside.sh`를 돌린다. 개인 D-Bus, 화면 낭독기가 켜졌다고 알리는 AT-SPI 버스, 헤드리스 컴포지터, 빈 `GLASSLET_*` 폴더. 호스트의 버스·런타임 폴더·화면은 컨테이너에 없다.
- `e2e.py`가 시나리오를 돈다. 키는 `wtype`, 마우스는 `tools/vp`(wlr 가상 포인터), 상태는 AT-SPI 트리·데이터 파일·`glasslet-cli`로 읽는다. 단계마다 `grim` 화면.
- 결과: `OUT/results.tsv`(ID, 앱, PASS·FAIL·NOTE, 무엇, 근거), `OUT/shots/*.png`, `OUT/logs/`(앱 로그, `install.log`, `compositor.log`).

```sh
P=target-audit/pkg-$H
E2E_LANG=ko_KR.UTF-8 tools/e2e/linux/run.sh ubuntu $P/glasslet-suite_*_amd64.deb target-audit/e2e-ubuntu-ko
tools/e2e/linux/run.sh ubuntu $P/glasslet-suite_*_amd64.deb target-audit/e2e-ubuntu-en
COMPOSITOR=sway tools/e2e/linux/run.sh fedora $P/glasslet-suite-*.rpm target-audit/e2e-fedora-sway
tools/e2e/linux/run.sh fedora $P/glasslet-suite-*.rpm target-audit/e2e-fedora-kwin
```

| 시나리오 | 하는 일 |
|---|---|
| `calc` | `12*3`, `1/3`, 기록(y), 모드 탭, 설정(F3, Ctrl+,)과 Esc, 다시 켜도 결과 유지, 단추를 가상 포인터로 눌러 `78×9=702` |
| `memo` | Ctrl+N과 입력 → .md 생성, Ctrl+E, CLI `ls`·`new`·`lock`(암호문 확인)·`show`(종료 코드 4), 창의 ⋮을 마우스로 → 잠그기 → 암호 두 번 → 암호문 확인, 목록에서 잠긴 본문 숨김 |
| `clock` | 시계판 F 세 번, F1 키 목록, 알람 화면(2) → N → `0730` Enter → CLI로 07:30 확인, 타이머 화면(3) → Ctrl+N → `0010` Enter → 실행 중 |
| `day` | D W M X A 보기, Ctrl+N 카드 → Enter → .ics 생성, CLI `day ls`, Z 되돌리기, F11, 설정 |
| `todo` | N과 Ctrl+N → 제목 → 저장(첫 실행, 목록 없음), Space 완료, CLI로 추가한 할 일이 열린 앱에 보임, `glasslet-todo --add`, F11 |
| `tipsesc` | 다섯 앱에서 Esc 직후 F6으로 연 팁이 Esc로 닫히는지 3회씩 확인 |
| `calcsize` | Calc 창이 800px 화면에서 네 번 모두 604로 열리는지 확인 |
| `looks` | 다섯 앱을 밝은·어두운 모양으로 띄워 화면만 남김 |
| `cli` | `calc 2^10`, `--version` |

- 컨테이너는 실행 파일의 파일 권한(capability)을 막는다. `inside.sh`는 `sway`·`kwin_wayland`를 복사해서 돌린다.
- KWin(`--virtual`)은 클라이언트에게 가상 키보드와 화면 복사를 주지 않는다. Fedora KWin 실행은 `E2E_MODE=smoke`로 기동·접근성 트리·로그만 본다.
- `E2E_BIN=target/release`: 설치한 실행 파일 대신 이 폴더의 것을 돌린다(라이브러리는 패키지가 깐다). 고친 것을 패키지 전에 확인할 때.
- `E2E_DEBUG=1`: 클릭 좌표, sway 창 목록을 NOTE로 남긴다. `GLASSLET_DEBUG_KEYS=1`: 앱이 받은 키를 로그에.
- wtype는 호출마다 첫 키를 흘린다. `keys()`는 맨 앞에 Shift를 넣고 키 사이에 150 ms를 둔다. 팝업은 wtype가 끝나면 닫히므로 메뉴는 포인터로 연다.

## Flatpak

빌드는 소스에서 한다(오래 걸림). 작업 폴더는 `target-audit/` 아래에 두고 `TMPDIR`도 그리로 돌린다(`/tmp`는 tmpfs 할당량이 작다).

```sh
W=$PWD/target-audit/fp-$(git rev-parse --short HEAD); mkdir -p $W/tmp
(cd packaging/flatpak && TMPDIR=$W/tmp flatpak-builder --user --force-clean --disable-rofiles-fuse \
   --state-dir=$W/state --repo=$W/repo $W/build io.github.from104.glasslet.yml)
tools/e2e/linux/flatpak.sh $W
```

- `flatpak.sh`는 사용자의 Flatpak 설치를 건드리지 않는다. 앱은 별도 설치 폴더(`FLATPAK_USER_DIR=$W/user`)에 넣고 `HOME`과 `GLASSLET_*`는 `$W/scratch`로 돌린다. 화면은 `tools/iso/iso.sh` 안의 헤드리스 sway다.
- KDE 런타임은 시스템 설치에 있으면 그것을 쓴다. 없으면 사용자 저장소에서 `flatpak build-commit-from`으로 시험 저장소에 복사한다(원본은 읽기만 한다).
- 확인 항목: 다섯 앱 실행, Calc `12*3`, Todo 첫 실행 N 저장. 결과 화면은 `$W/scratch/shots/`.

## Android

`tools/e2e/android/e2e-android.py SERIAL APK_DIR OUT [앱...]`

- 에뮬레이터: `setsid -f ~/Android/Sdk/emulator/emulator -avd glasslet35 -port 5560 -gpu host -no-audio`, 부팅 확인 `adb -s emulator-5560 shell getprop sys.boot_completed`.
- `APK_DIR`에 `calc.apk`…`todo.apk`. 스크립트가 `adb install -r`, 실행, 접근성 트리(`uiautomator dump`의 text·content-desc)로 노드를 찾아 가운데를 탭한다. Slint는 첫 화면 뒤 잠시 있다가 트리를 채우므로 `launch()`가 트리를 기다린다.
- 휴대폰 입력기(Gboard 한국어)는 `input text`의 영문자를 한글로 조합한다. 입력하는 시험 글은 숫자와 괄호만 쓴다(`[9001] 2026`). 입력기를 끄면 Todo 시트에 글이 들어가지 않으므로 끄지 않는다.
- 첫 실행의 알림 권한 창은 「허용」을 누른다.
- 폴더블(`-avd glasslet-fold35`)에서는 앱마다 접기, 반쯤 접기, 펴기를 더 본다(같은 프로세스, Memo는 열어 둔 메모). 태블릿은 `qcalc35tab`.
- Clock 홈 위젯은 손으로: 홈 길게 누르기 → 위젯 → Glasslet Clock → 미리보기 → 추가. 위젯을 누르면 Clock이 열려야 한다.
- 에뮬레이터에는 이전 시험의 메모·위젯·화면 PIN이 남아 있을 수 있다. 첫 실행 경로는 `adb shell pm clear <패키지>`로 본다(Memo는 잠금 시험용 메모가 있으니 지우지 않는다).

## Windows

VM `win11`, 게스트 에이전트(`virsh qemu-agent-command`)로 다룬다. 시험용 MSI는 `packaging/windows/msi-in-vm.py`(커밋된 HEAD에서 만든다, docs/WINDOWS-BUILD.md).

깨끗한 Windows(VC++ 런타임 없음, 로그인 불필요)에서의 설치 시험은 `wintest`로 한다. `win11`에는 런타임이 있어 실행 파일의 런타임 누락이 드러나지 않는다.

```sh
wintest reset -n glasslet; wintest up -n glasslet
E2E_VM=wintest-glasslet E2E_USER=tester python3 tools/e2e/windows/e2e-win.py GlassletSuite-….msi target-audit/e2e-win
```

```sh
python3 packaging/windows/msi-in-vm.py --no-split            # target-audit/msi-<hash>/
python3 tools/e2e/windows/e2e-win.py target-audit/msi-<hash>/GlassletSuite-0.4.1-x86_64.msi target-audit/e2e-win [app...]
```

- VM 데스크톱에는 기현님의 개인 메모(스티커 메모)가 있다. 스크립트는 시작할 때 모든 창을 최소화하고(`Shell.Application.MinimizeAll`) 끝날 때 되돌린다. 유리 뒤로 메모가 비치지 않게 하기 위해서다. 화면은 앱 창 영역만 잘라 남기고 전체 화면 파일은 바로 지운다.
- 키를 보내기 전에 앞 창이 그 앱인지 확인한다(`GetForegroundWindow`). 아니면 키를 보내지 않고 FAIL로 남긴다. 다른 창에 글자가 들어가는 일을 막는다.
- 앱은 시험이 띄운 PID로만 끈다. 기현님이 같은 앱을 띄워 두었으면 그대로 둔다. 키를 보내기 전 2초 기다린다. 창 위치를 얻는 숨은 PowerShell이 앞 창을 잠깐 가져갈 수 있다.
- 잠금 화면(LogonUI)이면 스크립트가 멈춘다. 잠금 해제는 기현님만 한다.
- 같은 MSI의 원본 파일을 VM에서 지운 뒤 다시 설치하면 1603이 난다(원본 없음). 설치된 앱은 그대로라 시험은 이어진다.
- 설치는 `msiexec /qn`, 위치는 `C:\Program Files\Glasslet`. 파일은 `guest-file-write`로 64 KiB씩 보낸다(인자 하나가 128 KiB를 넘으면 virsh 실행이 실패한다). 실행마다 새 파일 이름을 쓴다. 끊긴 실행이 옛 파일을 열어 둔 채일 수 있다.
- GUI 앱은 사용자 세션에서 띄운다: `schtasks /create /ru from104 /it ...` 다음 `/run`, 실행마다 새 작업 이름. 앱마다 `C:\e2e\<앱>`을 지우고 빈 `GLASSLET_*` 폴더로 첫 실행을 만든다.
- 사용자 세션의 PowerShell 스크립트는 `-ExecutionPolicy Bypass`가 있어야 돈다(정책이 Undefined면 Restricted). 창 위치는 `SetProcessDPIAware` 뒤 `GetWindowRect`로 물리 픽셀을 받아 `virsh screenshot`과 맞춘다.
- 키는 `virsh send-key win11 --codeset linux KEY_…`, 마우스는 QMP `input-send-event`(절대 좌표 0..32767).

## 결과 정리

1. `results.tsv`의 FAIL과 NOTE, 그리고 화면을 본다. 시험 도구 탓인지 앱 탓인지 가린다(예: 휴대폰 입력기 조합, wtype의 첫 키).
2. 앱 탓인 것만 시험 보고서(`docs/TEST-REPORT-날짜.md`)의 발견 목록에 적는다. 설계대로인 것은 근거 문서를 적고 뺀다.
3. 한꺼번에 고치고 경고 점검(`tools/warnings.sh`)과 `cargo test --workspace`, 같은 시나리오 재실행, agy 교차 검증 순서로 닫는다.
