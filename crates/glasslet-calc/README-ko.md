# Glasslet Calc

[English](README.md)

키보드만으로 쓰는, 유리판 같은 계산기. [Glasslet Suite](../../README-ko.md)의 앱.

![넓은 창의 Glasslet Calc: 단위 모드와 옆의 기록](../../docs/screenshot.png)

Glasslet Calc는 [QCalc](https://github.com/from104/qcalc)의 후속작이다. QCalc 0.13.7의 기능을 QCalc의 배치와 단축키 그대로 모두 담았다. Rust와 [Slint](https://slint.dev)로 만든 네이티브 프로그램 하나로 동작하며 웹 엔진 없음.

## Glasslet Calc를 쓰는 이유

- **모든 기능을 키보드로.** 키, 모드, 화면, 목록마다 한 키나 짧은 단축키 지정. 손가락 하나, 입에 문 젓가락, 스위치로 쓰는 사람을 위한 설계.
- **정확함.** 유효숫자 64자리까지 처리. `0.1 + 0.2`는 정확히 `0.3`.
- **파일 하나.** 릴리스 빌드는 15MB짜리 실행 파일 하나.
- **비쳐 보이는 유리.** 테두리 없는 반투명 창, 색조 13가지, 투명도 슬라이더. 유리는 앱이 직접 그려서 어느 데스크톱에서나 같게 보임.
- **QCalc 자료 그대로.** QCalc의 설정 JSON과 기록 CSV를 읽고 쓴다.

## 주요 기능

### 다섯 가지 계산기

| 모드 | 하는 일 |
|---|---|
| 계산 | `+ − × ÷`, `%`, `x²`, `√x`, `1/x`, `±`. 시프트 층에 `xⁿ`, `ⁿ√x`, `10ⁿ`, `x%y`, `x!`, `sin`/`cos`/`tan`(도), `int`, `frac`, π, φ, e, π/2, ln 10, ln 2 |
| 단위 | QCalc의 16개 분류, 175개 단위. 온도는 정확한 식으로 변환. 빠른 키 `×2 … ÷1000` |
| 환율 | QCalc의 340개 통화. 환율은 Frankfurter에서 받고 실패하면 fawazahmed0(와 그 jsDelivr 사본)에서 받음. 12시간에 한 번까지만 받으며 오프라인으로 시작해도 내장 환율로 동작. 빠른 키 `+5 … −100`, `×10 … ÷1000` |
| 진법 | 2·8·10·16진수, 워드 크기 ∞/4/8/16/32/64, `<<` `>>` `AND` `OR` `XOR` `NOT` `NAND` `NOR` `XNOR`, 시프트 층의 A–F |
| 수식 | 식 전체를 한 번에 입력: `+ − × ÷ ^ % !`, 괄호, 곱셈 생략(`2pi`), `@`(현재 숫자), `$`(메모리), `deg`/`rad`, π e φ τ, 함수 26개(`sqrt`, `nthRoot`, `log`, `gcd`, `round`, `sin`, `asin` …). `?`로 목록 표시 |

### 결과 칸
- 숫자 위 줄에 방금 한 계산(`12 + 3 =`)을 표시. 두 번째 숫자를 입력하는 동안에는 첫 숫자를 표시. 칸 높이 고정.
- 대기 중인 연산자를 아이콘으로 표시. 메모리 사용 중이면 칩을 표시하고 칩을 누르면 메모리 값을 3초 동안 표시.
- 칸을 클릭하거나 오른쪽 클릭하면 **표시된 결과 복사**, **결과 숫자 복사**, **붙여넣기** 메뉴. 보조 칸에 붙여넣으면 역변환해서 입력.
- 긴 숫자는 칸에 맞게 축소. 마우스를 올리면 전체 숫자 표시.

### 키
- **시프트:** `'` 한 번은 다음 키 하나에만, 두 번은 잠금. 시프트 기능은 키 위에 작게 표시. 이 표시를 끄면 시프트 중 글자가 바뀜.
- **길게 누르기:** 키를 0.6초 누르면 반대 층 기능 실행. 그 기능을 1초 동안 키 위에 표시.
- **마우스 올리기:** 0.5초 뒤 해당 키의 단축키를 툴팁으로 표시.
- 현재 진법에서 쓸 수 없는 키는 그렇다고 표시.

### 기록
- 모든 계산을 로컬 시간(`2026-11-27 00:42:05.441`)과 함께 100개까지 저장.
- 기록마다 메뉴(오른쪽 클릭, 길게 누르기, ⋮): 메모, 표시된 결과, 결과 숫자, 시간, 수식 복사 / 메인 칸, 보조 칸, 수식 칸에 불러오기 / 삭제. 삭제는 8초 동안 토스트에서 되돌릴 수 있음.
- 메모, 메모·계산·시간 검색과 일치 부분 강조, 맨 위로 버튼, 글자 크기 3단계.
- CSV 내보내기와 가져오기, 전체 삭제(가져오기와 삭제는 확인 후 실행).

### 그 밖에
- 동작마다 위쪽에 토스트 표시: 완료, 오류, 실행취소가 있는 경고.
- 시작할 때 짧은 팁(QCalc의 팁 15개) 표시. 끌 수 있음.
- 좁은 화면, 그리고 660px부터는 기록이 키 옆에 붙는 넓은 화면.
- 끌 수 있는 화면 전환 효과와, 메뉴·대화상자·툴팁의 페이드 효과.
- 한국어와 영어. 시스템 언어를 따르거나 설정에서 선택.
- 화면 낭독기: 모든 키와 칸에 이름이 있고 계산이 끝나면 결과를 읽음.
- 항상 위에 표시.

## 키보드 단축키

### 어디서나

| 키 | 동작 |
|---|---|
| `←` `→`, `Ctrl+PgUp` `Ctrl+PgDn`, `Ctrl+Tab` | 이전 / 다음 모드 |
| `Ctrl+1` … `Ctrl+5` | 계산, 단위, 환율, 진법, 수식 |
| `F1` `F2` `F3` `F4` `F5` | 도움말, 정보, 설정, 기록, 팁 |
| `Esc` | 화면, 목록, 메뉴 닫기 |
| `y` | 기록 |
| `o` | 설정 |
| `p` | 다음 색조 |
| `;` | 키 위 시프트 표시 켜고 끄기 |
| `,` | 자릿수 묶기 켜고 끄기 |
| `Alt+,` | 3자리 / 4자리 묶기 |
| `[` `]` | 소수 자릿수 줄이기 / 늘리기 |
| `Alt+t` | 항상 위에 표시 |
| `Alt+i` | 0에서 시작 |
| `Alt+n` | 모드마다 따로 숫자 형식 |
| `q` | 끝내기 |

### 계산

| 키 | 동작 | 시프트 키 | 동작 |
|---|---|---|---|
| `0`–`9` `.` | 숫자 | `z` `x` `c` | π, φ, e |
| `+` `-` `*` `/` | 연산자 | `a` `s` `d` | π/2, ln 10, ln 2 |
| `Enter` `=` | 계산 | `r` `t` | xⁿ, ⁿ√x |
| `Backspace` | 한 글자 지우기 | `f` `g` `h` | 10ⁿ, x%y, x! |
| `Delete` | 지우기 | `Q` `W` `E` | sin, cos, tan |
| `u` `i` `j` `k` `l` | x², √x, ±, %, 1/x | `v` `b` | int, frac |

`×`나 `÷` 뒤의 `%`: `a × b %`는 a의 b퍼센트, `a ÷ b %`는 a가 b의 몇 퍼센트인지.

### 메모리

| 키 | 동작 |
|---|---|
| `Ctrl+Enter` | MS (저장) |
| `Ctrl+Backspace` | MR (불러오기) |
| `Ctrl+Delete` | MC (지우기) |
| `Ctrl++` `Ctrl+-` `Ctrl+*` `Ctrl+/` | M+ M− M× M÷ |

`'` 다음에 누르는 키는 같은 자리의 시프트 키로 동작. 따라서 `'` `Delete`가 MC.

### 단위, 환율, 진법

| 키 | 동작 |
|---|---|
| `#` | 단위 분류 / 환율 새로 받기 / 워드 크기 |
| `<` `>` | 원본 / 대상 고르기 |
| `\` | 서로 바꾸기 (바뀐 값이 숫자가 됨) |
| `Alt+\` | 단위, 기호, 진법 표시 켜고 끄기 |
| `Ctrl+\` | 진법 표시를 앞 / 뒤로 |
| `f g h`, `Q W E`, `a s d`, `z x c` | 시프트 층의 빠른 키 (×2, ÷2, ×10, ÷10 …; 환율은 +5, −5) |
| 진법: `u` `i` `j` `k` `l` | x<<y, x>>y, AND, OR, XOR |
| 진법 시프트: `r` `t` `f` `g` `h`, `Q` `W` `E`, `a s d z x c` | x<<1, x>>1, x<<4, x>>4, NOT, NAND, NOR, XNOR, D E F A B C |

목록에서는 글자를 입력해 찾고, `↑` `↓`로 이동, `Enter`로 선택, `*`로 즐겨찾기, `Esc`로 닫는다.

### 수식

| 키 | 동작 |
|---|---|
| `Space` | 수식 편집 |
| `Enter` | 계산 |
| `↑` `↓` (편집 중) | 이전 수식 |
| `?` | 함수와 상수 |
| `@` `$` | 현재 숫자, 메모리 |
| `Esc` | 편집 끝내기 |

### 클립보드

| 키 | 동작 |
|---|---|
| `Ctrl+C`, `Ctrl+Insert` | 표시된 결과 복사 |
| `Ctrl+V`, `Shift+Insert` | 숫자 붙여넣기 |
| `Alt+C`, `Alt+Insert` | 보조 칸 결과 복사 |
| `Alt+V` | 보조 칸에 붙여넣기 |

### 기록

| 키 | 동작 |
|---|---|
| `Ctrl+F` | 검색 |
| `Ctrl+Z` | 마지막 삭제 되돌리기 |
| 클릭, `Ctrl`+클릭, `Shift`+클릭, `Ctrl+A` | 기록 고르기 (`Delete` 로 지우기, `Esc` 로 풀기); 두 번 클릭하면 숫자를 계산기로 |
| `Ctrl+[` `Ctrl+]` | 글자 작게 / 크게 |
| `↑` `↓`, `PgUp` `PgDn`, `Home` `End` | 스크롤 |

## 설치

Calc는 GitHub 릴리스의 Glasslet Suite 패키지에 포함: deb와 rpm(`glasslet-suite`), Flatpak, Snap, Windows MSI. macOS는 Calc만 든 dmg. [패키지](../../README-ko.md#패키지) 참고.

소스에서 빌드해 실행도 가능:

```sh
cargo run --profile fast -p glasslet-calc   # 평소에 쓰는 빠른 빌드
cargo build --release -p glasslet-calc       # target/release/glasslet-calc
```

### 명령줄에서

`glasslet-cli calc`는 창 없이 같은 엔진, 기록, 환율을 사용: `glasslet-cli calc "2^64+1"`, `calc unit 10 km mi`, `calc cur 100 USD KRW`. [glasslet-cli](../glasslet-cli/README-ko.md) 참고.

Linux에서는 일반 데스크톱 라이브러리(fontconfig, freetype, xkbcommon, OpenGL)가 필요하다. Wayland 세션에서는 항상 위에 표시가 동작하도록 XWayland로 실행한다. 네이티브로 실행하려면 `GLASSLET_WAYLAND=1`을 지정한다.

설정, 기록, 받은 환율은 `~/.config/glasslet/calc`에 저장(Windows는 `%APPDATA%\glasslet\calc`, macOS는 `~/Library/Application Support/glasslet/calc`). `GLASSLET_CONFIG_DIR`로 `glasslet` 폴더 위치를 바꿀 수 있다. 내보낸 파일은 다운로드 폴더에 저장.

## 기여하기

번역, 접근성, 버그 신고: [CONTRIBUTING-ko.md](../../CONTRIBUTING-ko.md). 빌드와 코드 구조: [DEVELOP-ko.md](../../DEVELOP-ko.md). 변경 내역: [CHANGELOG-ko.md](../../CHANGELOG-ko.md). 계획: [ROADMAP.md](../../ROADMAP.md).

## 라이선스

Glasslet 코드는 [MIT](../../LICENSE) 라이선스. [Slint](https://slint.dev)는 Royalty-free License 2.0으로 사용하며 정보 화면에 "Made with Slint"를 표시한다. 결과 글꼴 Glasslet LCD는 [DSEG](https://github.com/keshikan/DSEG)로 만들었고 SIL Open Font License 1.1을 따른다. 그 밖의 서드파티 저작물: [docs/LICENSES.md](../../docs/LICENSES.md).
