# Changelog

[English](CHANGELOG-en.md)

Glasslet의 주요 변경 사항 기록.

형식은 [Keep a Changelog](https://keepachangelog.com/ko/1.1.0/), 버전은 [유의적 버전](https://semver.org/lang/ko/) 기준.

## [Unreleased]

## [0.4.3] 2026-12-17

0.4.2 이후 버그 수정. Day의 여러 캘린더에 든 같은 일정 동기화, Day 설정 계정 줄, Android Memo·Clock 동기화 권한, Android 빌드 경고. 패키지는 deb, rpm, Flatpak, MSI, 앱별 Android APK.

확인 환경: 릴리스 CI 시험 빌드(0d022e9)의 패키지를 설치한 실기 시험(`docs/E2E-TEST.md`). deb는 Ubuntu 26.04 컨테이너(한·영 39/39), rpm은 Fedora 44 컨테이너(sway 39/39, KWin 16/16: 첫 실행은 Calc 접근성 트리가 늦게 떠 15/16, 다시 돌려 통과), Flatpak은 별도 설치(다섯 앱 실행, Calc 12×3=36, Todo 첫 실행 N), MSI는 Windows 11 VM(설치, 버전 0.4.3, Calc·Clock·Day·Todo 실행, CLI 12×3=36, Todo N 직후 입력 15키 모두 저장: VM 입력기가 한글 상태라 글자는 자모), APK 다섯 개는 릴리스 키로 빌드해 Android 에뮬레이터 API 35(21/21), Memo·Clock 매니페스트에 `INTERNET`. 모든 패키지에 내장 구글 클라이언트 확인. Day: 같은 UID 일정을 두 캘린더에 가져오면 둘 다 들어오고 한쪽 고치기·지우기가 다른 쪽에 닿지 않음(CLI). gofu의 deb 0.4.3에서 실제 구글 계정 Day 동기화(여러 캘린더에 든 같은 일정 포함)는 기현님이 확인, 동기화 상태 v2·오류 없음. 미확인: Windows Memo(VM에 이미 떠 있어 띄우지 않음)와 Memo·Clock·Day 키 조작, 다른 앱의 실제 구글 계정 동기화, 실제 휴대폰의 Memo·Clock 동기화, 실제 GNOME·KDE 세션.

### 변경
- Android 빌드 경고 2건 제거: Android Gradle Plugin 8.13.0→9.2.0, Gradle 8.14.3→9.4.1(SDK XML v4 해석). 화면 크기 변화 감지를 `ComponentCallbacks`(API 34부터 deprecated된 `onLowMemory`)에서 `DisplayListener`로 교체. AGP 9가 기본으로 넣는 kotlin-stdlib는 `android.builtInKotlin=false`로 제외해 APK 크기 유지.

### 수정
- Day 클라우드 동기화: 한 계정의 두 캘린더에 같은 일정(같은 iCalUID)이 있으면 "already in another calendar here; not synced"로 거부하고 계정에 「실패」가 계속 남던 문제 해결. 구글이 초대·복사된 일정에 그 일정이 든 캘린더마다 같은 iCalUID를 주기 때문. 이벤트 식별을 (캘린더, UID)로 바꿔 두 사본이 각 캘린더에 따로 들어오고, 한쪽 수정·삭제가 다른 쪽에 닿지 않음. 한 캘린더 안의 같은 UID 두 파일만 충돌로 봄. 동기화 상태 v2: 거부되며 변경 토큰이 지나간 일정을 받으려고 한 번 전체 목록을 받음.
- Day·`glasslet-cli day`: UID가 여러 캘린더에 있을 때 키는 `<캘린더 id>/<UID>[@rid]`. 캘린더 없는 UID로 바꾸기·지우기는 후보를 보이고 거부. 그 UID가 이미 있는 캘린더로 옮기기·되살리기도 거부. 앱 사이 링크는 UID만 씀. 가져오기는 대상 캘린더 안에서만 같은 UID를 찾음.
- Day 설정: 계정 줄의 긴 오류가 줄 폭을 밀어내 계정 이름과 다른 줄의 값·단추 글자가 빈 회색 칸으로 보이던 문제 해결. 선택 칸은 260px에서 말줄임. 동기화 오류는 종류별 짧은 한국어 문장(예: "네트워크에 연결하지 못했습니다")으로 보이고 원문은 오류 로그에 남음.
- Android 구글 로그인: 브라우저에서 동의하고 돌아오면 「구글 로그인 실패: network…」로 끝나던 문제 해결. 앱이 뒤에 있는 동안 Android가 그 앱의 네트워크를 막아(APP_BACKGROUND) 코드와 토큰을 바꾸는 요청이 실패했기 때문. 앱으로 돌아올 때까지 그 요청을 다시 보냄(로그인 대기 시간 안, 취소 가능). 다섯 앱 공통.
- 설정의 구글 동기화 칸: 로그인·동기화 오류를 원문 대신 종류별 짧은 문장으로 표시(예: 「구글 로그인 실패: 네트워크에 연결하지 못함」). 원문은 오류 로그에 남음.
- Android Memo·Clock 동기화 실패: 매니페스트에 `INTERNET` 권한 누락. Calc·Memo·Clock에 Day·Todo와 같은 백업 제외 규칙(`allowBackup="false"`, `dataExtractionRules`): 구글 로그인 토큰이 클라우드 백업·기기 간 전송에 실리지 않음.

## [0.4.2] 2026-12-16

Memo 메모별 암호와 암호 보드, `glasslet-cli` 정리, 메모리 누수·보안 점검 수정. 패키지는 deb, rpm, Flatpak, MSI, 앱별 Android APK.

확인 환경: 릴리스 CI 시험 빌드(dc514f4)의 패키지를 설치한 실기 시험(`docs/E2E-TEST.md`). deb는 Ubuntu 26.04 컨테이너(한·영 39/39), rpm은 Fedora 44 컨테이너(sway 39/39, KWin 16/16), Flatpak은 별도 설치(다섯 앱 실행, Calc 12×3=36, Todo 첫 실행 N), MSI는 Windows 11 VM(설치, 다섯 앱 실행, Calc 12×3=36, CLI `--json`), APK 다섯 개는 릴리스 키로 빌드해 Android 에뮬레이터 API 35(21/21). 모든 패키지에 내장 구글 클라이언트 확인. 0.4.1 CLI로 잠근 GLK1 메모를 0.4.2에서 열고 고친 뒤 0.4.1에서 다시 열림 확인. Todo 입력 수정 뒤 CI 시험 빌드(a01cadf)로 다시 확인: MSI는 Windows 11 VM 전체 시험과 N 직후 입력 4/4, deb는 39/39. 미확인: Windows의 Memo·Clock·Day 키 조작, 실제 구글 계정 로그인과 동기화, 실제 GNOME·KDE 세션, 실제 휴대폰.

호환 깨짐 두 가지:
- `glasslet-cli` 목록 `--json`이 모두 `{"v": 1, "items": [...]}`. clock 목록을 `jq '.[]'`로 읽던 스크립트는 `jq '.items[]'`로, 다른 목록의 `records`·`boards`·`accounts` 등 키는 `items`로 바꿀 것(아래 "변경").
- 0.4.2에서 새로 만드는 열쇠(처음 정하는 암호, 두 번째 암호, 보드 암호)로 잠근 메모는 새 형식 GLK2. 0.4.1 이하 앱은 이 메모를 손상으로 보고 읽기 전용으로 둠. 메모를 잠그기 전에 동기화하는 모든 기기를 0.4.2로 올릴 것. 0.4.1 이하에서 정한 암호로 잠그는 메모는 계속 GLK1.

### 추가
- Memo 메모마다 다른 암호(docs/MEMO-LOCK-KEYS.md). 잠글 때 암호를 고름: 이미 연 암호, 새 암호(이름 선택), 다른 메모에 쓰는 암호. 암호 하나는 자기 메모만 열고, 복구 키 하나는 모든 암호의 메모를 엶. 새 잠금 형식 GLK2(X25519 복구 봉인, 열쇠 이름, 제목 줄을 AAD에 포함). 예전 GLK1 메모는 그대로 열리고 그대로 저장됨. 0.4.1 이하 앱은 GLK2 메모를 손상으로 보고 읽기 전용으로 두며 고쳐 쓰지 않음.
- Memo 암호 보드: 보드 메뉴 "보드 잠그기"가 그 보드만의 암호를 정함. 닫힌 보드 창은 판 전체를 흐린 글줄 무늬와 암호 카드로 덮고 메모 틀을 그리지 않음. 보드에 넣는 메모는 보드 암호로 잠기고 제목 줄을 쓰지 않음. `board.json`에 `lockKey`(확인용 암호문)와 예전 앱용 `locked`.
- Memo 잠금 화면 새 디자인: 가운데 유리 카드(빛 고리 아이콘, 안에 보기·열기 단추가 든 암호 칸, 오류는 칸 아래 한 줄, 여는 동안 아이콘이 숨쉼). 잠긴 메모, 암호 고르기, 새 암호, 복구 키, 보드 덮개가 같은 카드를 씀. 카드 뒤에는 글줄 무늬를 그리지 않음.
- `glasslet-cli memo key ls|split|merge|passwd|rename`: 열쇠 목록, 메모를 새 암호로 나누기, 한 열쇠로 합치기, 열쇠별 암호 바꾸기, 이름 바꾸기. `memo lock --new-key [--name N]|--key PREFIX`, `--board B --new-key`(암호 보드). `--password-file F`: 열쇠 여럿의 암호(`PREFIX<TAB>암호` 또는 암호만, 최대 32번 시도). `mv --reseal`: 다른 열쇠의 메모를 암호 보드로 옮기며 보드 열쇠로 다시 봉인.
- Memo *즉시 가리기*: 메모 창 … 메뉴와 오른쪽 누르기 메뉴(잠긴 메모가 보이는 창), 키 `F12`(메모 창, 목록, 보드), `glasslet-cli memo hide`. 열린 잠긴 메모를 모두 가리고 열쇠를 메모리에서 지움. 저장 안 된 글은 먼저 씀.
- 가려진 잠긴 메모 창에 흐린 글줄 무늬. 실제 글과 무관하게 가릴 때마다 무작위로 그리고, 가운데 암호 칸 둘레는 비움. 빈 종이 대신 메모 모양 유지.
- Memo 메모 창·보드 창 띠의 팔레트 오른쪽에 메모 목록 보이기·숨기기 단추(보드 창은 최소화 오른쪽). 보드 안 메모 틀과 폰에는 없음. 보드 창 띠는 `+`, 고정, 이름, 검색 … 숨긴 메모, 팔레트, 목록, `⋮`(보드 메뉴), `–`, 최대화, `×` 순(메모 창과 같은 자리). 최대화는 창 관리자 최대화, 머리 빈 곳 두 번 누르기도 같음.
- `glasslet-cli sync pause [--for 1h]`·`sync resume`(`memo sync pause|resume` 같음). 이 PC에서 Memo·Todo·Day·설정의 자동 동기화를 멈춤. 1분~24시간, 지나면 스스로 끝남. 손으로 하는 `sync now`는 그대로. `sync status`·`memo sync status`에 표시.
- `glasslet-cli memo import --jsonl`: 표준입력 한 줄마다 메모 하나(`text`, `title`, `board`, `tint`, `created`). 쓰기 전에 모든 줄을 검사하고 잘못된 줄이 있으면 아무것도 만들지 않음(종료 코드 2). 잠긴 보드는 `--password-stdin` 한 번으로 전부. 파일 `import`도 `--password-stdin`을 받음.
- `glasslet-cli memo new|import --created WHEN`: 메모의 id와 파일 시각을 그 날짜로. 파일 `import`는 기본으로 원본 파일의 시각을 씀(`--created now`는 예전처럼 지금).
- `glasslet-cli memo lock --titles hide|show`: 설정 `hideLockedTitles`를 바꾸고 잠긴 메모를 모두 다시 봉인. 실행 중인 Memo도 settings.json에서 이 설정을 받아 다시 봉인함.
- 잠긴 메모의 `# 제목` 줄을 평문으로 남기는 CLI 쓰기(`new`, `import`, `edit`, `mv`, `lock`)는 stderr와 JSON `warnings`로 경고. 도움말과 에이전트 스킬에 제목 줄이 디스크와 Drive에 평문으로 남는다는 안내 추가.
- `glasslet-cli <앱> <명령> --help`: 그 명령의 줄만 출력. `ls`·`list`, `rm`·`remove`·`delete`는 모든 명령에서 같은 뜻(`todo list`는 예외로 목록 관리). 최상위 도움말에 종료 코드 3·4.
- `glasslet-cli clock timer rm ID`(`remove`·`delete`). 타이머 삭제.

### 변경
- `glasslet-cli`의 모든 목록 `--json`을 `{"v": 1, "items": [...]}` 한 모양으로 통일(호환 깨짐). clock 목록(alarm·timer·stopwatch·reminders ls, alarm next·on·off·rm·restore, history, holidays, now)은 맨 배열이던 것이 이 모양이 됨(`jq '.[]'` → `jq '.items[]'`). 다른 목록의 예전 키는 `items`로 바뀜: calc history ls `records`, history trash `entries`, unit `categories`, cur `currencies`, memo board ls `boards`, memo key ls `keys`, google accounts `accounts`. `root`, `source`, `fetchedAt`, `drive` 같은 부가 필드는 그대로. 항목 안의 필드는 바뀌지 않음.
- `clock timer stop`이 타이머를 지우던 것을 원래 길이로 멈춘 채 남기도록 수정(스톱워치의 stop과 같음). 삭제는 `timer rm`.
- Memo 창 최소 높이 276px→144px(제목과 본문 두 줄 정도). 짧은 창에서 잠금 칸은 스크롤.

### 수정
- Todo: N 바로 뒤에 친 첫 글자가 사라지고 이어진 키가 목록 명령으로 가던 문제 해결(Windows에서 발생, 0.4.1도 같음). 화면이 그려지기 전에 키가 오면 높이 0에서 자라던 새 줄의 칸이 잘려 보이지 않는 것으로 처리됐음. 입력용 새 줄은 처음부터 제 높이로 자리 잡고 서서히 나타남.
- Todo: 창이 잠시 다른 창 뒤로 가면 입력 중인 새 줄·제목 편집이 끝나던 문제 해결. 창 밖으로 포커스가 나가도 편집 유지, 창 안에서 포커스가 옮겨 갈 때만 종료.
- Memo: 키가 닫혀 내용이 가려진 잠긴 메모 창을 ×·Alt+F4·목록의 숨기기로 닫으면 빈 메모로 보고 휴지통에 넣던 문제 해결(되돌리기 알림도 없었음).
- Memo: 닫은 메모 창이 숨긴 채로 남아 렌더러와 화면 버퍼를 쥐고 있던 문제 해결. 메모 40개를 한 번씩 열고 닫으면 196 MB가 늘었음. 저장이 끝나고 묻는 것이 없는 창은 닫을 때 해제하고, 다시 열면 새로 만듦.
- Memo에서 메모나 보드를 잠근 뒤에도 자동 잠김 시간(기본 5분)까지 내용이 보이던 문제 해결. 잠그면 바로 가림. 첫 잠금은 복구 키 확인 뒤 가림.
- Memo가 켜져 있을 때 CLI나 편집기로 바꾼 메모가 "쓰고 5초 뒤 동기화"를 일으키지 않고 3분 주기를 기다리던 문제 해결. 동기화가 내려받은 변경은 제외(끝난 뒤 3초).
- `glasslet-cli clock timer|stopwatch` 조작 뒤 출력이 명령 전 상태(`pause` 뒤 "running")를 보일 수 있던 경쟁 조건 해결. Clock이 저절로 쓴 상태 파일을 응답으로 읽던 것이 원인. 이제 그 항목이 바뀐 상태를 기다림(최대 2초).
- `glasslet-cli`에서 `--help`를 인자로 받아 실행되던 문제 해결. `day quick --help`는 "--help" 일정을 만들었고, `clock resume-all --help`·`calc memory clear --help`는 명령을 실행했고, `day import --help`·`google remove --help`는 `--help`를 파일·계정으로 읽음. 이제 `-h`·`--help`는 어디에 있든 도움말만 출력. 모든 하위 명령에 대해 파일이 바뀌지 않는지 확인하는 시험 추가.
- `glasslet-cli memo board --help`가 sync 도움말을, `memo lock --help` 등 하위 명령이 memo 전체 도움말을, todo·day·clock·sync·google 하위 명령이 종료 코드 2를 내던 문제 해결.
- `glasslet-cli memo new|import`에 `--password-stdin`을 주었는데 잠긴 보드가 아니면 평문으로 쓰던 것을 종료 코드 2로 거부. `--created`는 1970~9999년만, 열 자리 숫자(초)와 시간대 이름은 거부.
- `memo lock --titles`가 휴지통의 잠긴 메모도 다시 봉인. `--data-dir`와 함께면 종료 코드 2(설정은 Memo 자신의 것).
- `sync pause` 중에도 앱의 "지금 동기화"는 설정 동기화까지 실행. Todo 창 포커스 동기화는 일시 정지를 따름.
- `glasslet-cli memo ls`에서 제목을 숨긴 잠긴 메모가 "(empty)"로 보이던 문제 해결("(locked)").
- Day·Todo 제목 띠의 네모 단추와 제목 띠 두 번 누르기가 전체 화면이 되어 패널과 작업 표시줄을 덮던 문제 해결. 이제 창 관리자의 최대화라 작업 영역에서 멈춤(KDE, GNOME, Windows). 단추는 최대화·이전 크기로 아이콘과 이름, `F11`은 전체 화면 그대로. 최대화 상태로 닫으면 최대화로 다시 열림. `glasslet-cli day|todo maximize [on|off]`, 앱 인자 `--maximize`.
- `write_atomic` 임시 파일 이름에 프로세스별 토큰 추가. Flatpak처럼 pid가 겹치는 두 프로세스가 같은 임시 파일을 지워 서로의 저장을 망칠 수 있던 경쟁 해결(이름이 겹치면 지우지 않고 다음 이름).
- `write_atomic`: 같은 pid로 남은 낡은 임시 파일 때문에 저장이 실패하던 문제, 실패한 쓰기가 임시 파일을 남기던 문제, chmod를 받지 않는 폴더에서 저장이 실패하던 문제 해결.
- Windows: 쓰기 잠금 파일(`.lock`)을 만들 때 "접근 거부"가 나면 저장을 실패로 끝내지 않고 잠금 대기 시간까지 다시 시도. 다른 프로세스가 막 지운 잠금 파일이 아직 지워지는 중일 때 나는 오류(CI 동시 쓰기 시험에서 발생, VM에서는 재현 안 됨). Day·Todo·Memo·CLI 공통.

### 보안
- 잠긴 메모: 새 열쇠를 봉인할 복구 공개키를 마지막에 연 머리에서 가져오던 문제 해결. 한 열쇠의 비밀번호와 동기화 폴더 쓰기 권한이 있으면 복구 포장을 자기 것으로 바꿔 이후 새 열쇠·비밀번호 변경을 열 수 있었음. 이제 기기 상태 폴더(`memo/recovery-pin`)에 고정하고, 다른 복구 키를 가리키는 메모는 그 열쇠의 머리를 고정한 키로 다시 포장하고 열린 메모 창과 알림으로 경고. `memo lock --new-recovery`는 고정된 키가 있어도 새 복구 키를 만들어 고정을 바꾸고, 첫 잠금은 고정된 복구 키가 있으면 새 복구 키를 안내하지 않음.
- 잠긴 메모(v2)의 복구 키 포장에 위수가 작은 X25519 임시 공개키가 오면 손상으로 거부. 공유 비밀이 0이 되어 누구나 계산할 수 있는 포장이었음. 봉인할 때도 그런 복구 공개키를 거부.
- 잠긴 메모 헤더의 Argon2 비용 상한을 1 GiB·16회에서 앱이 쓰는 값의 두 배(128 MiB·6회·4레인)로 낮춤. 동기화되거나 심어진 파일이 비밀번호를 칠 때마다 폰 메모리를 바닥내지 못하게 함.
- 새로 만드는 데이터 파일(메모, 동기화 상태, 설정)이 umask대로 다른 사용자도 읽을 수 있게 만들어지던 것을 0600으로 수정. 다시 쓰는 파일은 원래 권한 유지. 0600으로 바꾸는 파일도 쓰기와 chmod 사이에 열려 있던 틈이 없어짐.

## [0.4.1] 2026-12-14

접근성·앱 사이 일관성·짧은 팁 정리(`docs/PLAN-0.4.1.md`), Memo 잠금(같은 `.md` 안의 암호문), Clock 숫자·넘김 시계판과 Android 홈 화면 위젯, `glasslet-cli memo`, Todo 공유 받기. Snap 제외. 패키지는 deb, rpm, Flatpak, MSI, 앱별 Android APK.

0.4.0 이하 앱은 잠긴 메모를 글자 덩어리로 보여 주고 그 앱에서 고치면 암호문이 깨짐. 메모를 잠그기 전에 동기화하는 모든 기기를 0.4.1로 올릴 것.

확인 환경: 릴리스 CI 시험 빌드(9b8608d)의 패키지를 설치한 실기 시험(`docs/E2E-TEST.md`). deb는 Ubuntu 26.04 컨테이너(한·영 39/39), rpm은 Fedora 44 컨테이너(sway 39/39, KWin 16/16), Flatpak은 별도 설치(다섯 앱 실행, Calc 12×3=36, Todo 첫 실행 N), MSI는 Windows 11 VM(설치, 다섯 앱 실행, Calc), APK 다섯 개는 릴리스 키로 빌드해 Android 에뮬레이터 API 35(21/21). 모든 패키지에 내장 구글 클라이언트 확인. 구글 로그인은 실제 계정으로 확인(동기화 전반은 제외). 미확인: Windows의 Memo·Clock·Day·Todo 키 조작, Flatpak 안의 UNIM 입력기, 실제 GNOME·KDE 세션, Clock 위젯의 다음 알람 표시와 휴대폰 알람 울림, 실제 휴대폰의 터치와 지문, 실제 구글 계정의 동기화 전반.

### 추가
- Memo 잠금: 메모 메뉴 **잠그기**·**잠금 풀기**. 앱 공통 암호 하나(Argon2id), 본문은 XChaCha20-Poly1305 암호문으로 같은 `.md` 안에 저장, 제목 줄만 보임. 처음 잠글 때 암호 두 번 입력과 복구 키 한 번 표시. 잠긴 메모 창은 암호 칸이 덮음, 목록은 자물쇠와 제목만, 검색은 제목만. 설정 **잠긴 메모 다시 잠김**(1·5·15·60분, Memo를 끌 때). `glasslet-cli memo lock|unlock`(`--set`, `--password-stdin`), 잠긴 메모의 `show`·`edit`는 암호 없으면 종료 코드 4. 설계는 `docs/MEMO-LOCK-DESIGN.md`. 좁은 휴대폰 화면에서는 복구 키를 두 줄로 표시.
- Memo 잠금 2단계: 보드 전체 잠금(보드에 넣거나 새로 만든 메모도 잠김), 암호 바꾸기(복구 키 유지), 잠긴 메모 제목 숨기기, 화면을 잠그면 함께 잠김(GNOME·freedesktop·logind, Windows, Android 화면 꺼짐), Android 지문·PIN으로 열기(Keystore 키. 휴대폰 PIN으로도 열림). `glasslet-cli memo lock --change-password`, `lock|unlock --board`.
- Memo 설정 **데이터 폴더 바꾸기…**: 시스템 폴더 선택 창(`glasslet_shell::pick`: Linux XDG 포털, 포털이 없으면 kdialog·zenity, Windows 셸 대화상자)으로 고르고 복사·확인 뒤 다시 시작. 다른 폴더를 쓸 때 **기본 폴더로 되돌리기…**. 예전 "동기화 폴더로 옮기기…"를 대신하고 Windows에서도 보임.
- Android Memo: 여러 파일을 한꺼번에 받기(`SEND_MULTIPLE`, 파일마다 메모 하나, 처음 10개). 메모 메뉴와 목록 메뉴의 **파일로 공유**: .md 파일로 공유 시트에 넘김(앱 자체 `ShareFiles` 제공자, 읽기 전용, 고른 앱에만 권한).
- Memo: 목록의 보드 제목 줄은 화살표·아이콘·이름이 한 덩어리. 누르면 펼치기·접기, 두 번 누르면 보드 창 열기. 줄 끝의 눈 아이콘 버튼(툴팁 "보드 열기")으로도 열리며 예전 "보드 열기 ›" 글자를 대신함. 눈 아이콘은 마우스가 그 줄에 있을 때만 보이고 눌림(폰에는 없음, 줄을 누르면 묶음이 열림).
- Clock 시계판 고르기: 바늘, 숫자(세그먼트 글꼴, 초는 테두리 호), 넘김 카드(바뀔 때 접혀 넘어감, 동작 줄이기면 바로 바뀜). 설정 **시계판**, 시계판 메뉴, 시계 탭의 F 키, `glasslet-cli clock face [analog|digital|flip|next]`. 설정 `face`는 PC 사이 동기화. Glasslet LCD 글꼴은 `glasslet-ui/ui/fonts/`로 옮겨 Calc와 함께 씀.
- Clock Android 홈 화면 위젯: 시각, 날짜, 다음 알람(이름 포함). 누르면 Clock이 열림. 유리 모양, 밝음·어두움, 크기 조절 가능.
- Todo **할 일로**: Android 공유 시트와 텍스트 선택 메뉴, `glasslet-todo --add [-|TEXT] [--title T]`. 받은 글은 바로 할 일 하나가 됨(제목 = 공유 제목 또는 첫 줄, 메모 = 나머지·링크). 보고 있는 목록, 없으면 기본 목록에 넣고 상세를 엶. 되돌리기 가능. 규칙은 `glasslet_todo_core::share`, 받는 길은 Memo의 것(`Share.java`가 activity 메타데이터로 앱을 구분). 필터 보기(오늘 등)에서 받으면 필터를 풀고 그 목록을 보여 줌.
- Todo: 할 일 행의 기한 날짜 칩을 누르면 날짜 선택 창이 바로 열림(Google Tasks). 오른쪽 클릭은 그대로 행 메뉴.
- `glasslet-cli memo`: 메모 자체를 다루는 명령. `new`(표준입력, `--title`, `--board`, `--tint`, `--open`), `import`, `ls`·`search`(앱과 같은 순위, 초성), `show`(`--raw`), `edit`(텍스트, 표준입력, `--append`, `$EDITOR`), `mv`, `tint`, `open`, `rm`(`--purge`), `restore`, `trash ls|empty`, `board new|rename`, `--data-dir`. ID는 id 앞부분, 경로, 제목. 앱과 같은 `Store`·쓰기 잠금·카드를 씀.
- 에이전트 스킬 `skills/glasslet/`: Claude Code, Codex, Gemini CLI가 `glasslet-cli`로 다섯 앱을 다루는 법(Agent Skills 형식). 명령 참조는 CLI 도움말에서 생성(`tools/agent-skill/gen.sh`), 설치는 `tools/agent-skill/install.sh`.
- Memo, Clock, Day, Todo에 짧은 팁 8개씩(한·영). 처음 실행 때 한 번 열리고 이후 ≡ 메뉴 "짧은 팁"과 F5(Memo·Clock; Day·Todo의 F5는 동기화). 시작 시 보이기는 각 앱 설정의 `showTips`. Calc의 팁 창을 공용 `TipsDialog`로 옮김.
- 다섯 앱의 ≡ 메뉴에 "정보": 같은 정보 페이지(버전, 설명, 개발자, 라이선스, 링크, Made with Slint).
- 접근성: 화면 낭독기 포커스가 키 커서를 따라감(Clock 알람 행, Memo 목록, Todo 행, Day 월 칸·시간 칸). 목록은 이름 있는 묶음으로 나옴.
- 접근성: Menu 키와 Shift+F10으로 오른쪽 클릭 메뉴(다섯 앱).
- 접근성: 데스크톱 고대비 설정 따르기(포털 `contrast`, Windows 고대비 테마). 켜지면 유리가 불투명해지고 글자가 진해짐.
- 접근성: Calc 결과와 토스트를 화면 낭독기가 읽음(Qt 백엔드 live region 알림). 토스트는 나타날 때 한 번.
- Android: 휴대폰 글꼴 크기 설정을 앱 시작 때 반영(1.3배 × 시스템 배율).
- `tools/e2e/`: 설치한 패키지로 하는 실기 테스트. Linux는 Docker 컨테이너(Ubuntu 26.04·Fedora 44, sway·KWin)에 deb·rpm을 설치하고 wtype·가상 포인터·AT-SPI로 다섯 앱을 조작, Android는 에뮬레이터에서 uiautomator로, Windows는 VM에 MSI를 설치해 조작. 절차는 `docs/E2E-TEST.md`.
- `tools/a11y/`: AT-SPI 덤프·점검(`audit.sh`), Tab 경로(`tab-walk.sh`), Slint 정적 점검(`slint-lint.py`), 대비 계산(`contrast.py`), 화면 대비 측정(`pixel-contrast.py`). `tools/warnings.sh`: 경고 점검 한 번에.

### 수정
- 처음 실행한 데스크톱 Todo에서 N(새 할 일)이 아무 일도 하지 않던 문제 해결. 기본 목록이 아직 없으면 첫 할 일을 저장할 때 만듦.
- Todo 필터(오늘, 별표 등)를 고른 채 할 일을 다루던 일부 동작이 목록 화면 기준으로 돌던 문제 해결(§25에서 필터가 목록과 따로 남게 된 뒤 남은 검사). 오늘 필터에서 N으로 만든 할 일에 오늘 날짜, 별표 필터에서는 별표가 붙어 그 자리에 남음. 필터 중에는 순서 바꾸기·들여쓰기를 막음(보이지 않는 할 일 사이로 옮겨지던 문제). 완료 필터의 남김 동작도 필터를 따름.
- Calc: 가장 작은 글자로도 칸에 들어가지 않는 결과(진법 모드 소수, 최대 128자리)가 칸 끝에서 잘리고 진법 표시(₁₆)가 가려지던 문제 해결. 넘치는 끝을 줄임표로 줄이고 진법 표시는 그대로 보임.
- deb·rpm 의존성에 Qt Wayland 플랫폼 플러그인(`qt6-wayland`, `qt6-qtwayland`) 추가. 권장 패키지 없이 설치하면 XWayland가 없는 Wayland 세션이나 `GLASSLET_WAYLAND=1`에서 앱이 뜨지 않음.
- 한국어 문구: "할일"을 "할 일"로, "별표표시됨"을 "별표 표시됨"으로. Calc `=` 키 이름을 "계산"(탭 이름과 같음)에서 "등호"로. 저장된 기본 목록 이름 "할일"은 동기화 때문에 그대로 둠.
- 휴대폰에서 데스크톱 단축키 팁이 보이던 문제 해결. 다섯 앱에 휴대폰 팁(`docs/tips-phone-{ko,en}.md`)을 따로 두고 Android에서는 그것을 씀(`glasslet_shell::tips::pick_here`).
- 다크 룩에서 Calc 결과 숫자가 틴트와 상관없이 흰색으로 보이던 문제 해결. 강조색 잉크(`Look.ink`, `Look.lift`)가 `brighter`의 명도 넘침과 흰색 섞기 대신 색상을 유지한 채 OKLCH 명도만 필요한 만큼 올림. 결과 칸은 흰 광택 대신 어두운 우물이 되고, 보조 결과 칸 숫자도 강조색을 따름.
- 툴팁이 버튼 곁이 아닌 엉뚱한 곳에 그려지던 문제 해결. `KeyTooltip`이 창 좌표를 부모 좌표로 바꾸지 않아, 창 원점에 있지 않은 부모(보드 위 메모 틀) 안에서 어긋났고, 보드의 메모 틀마다 툴팁이 하나씩 더 그려짐. 이제 창 좌표를 변환하고, 보드에서는 보드의 툴팁 하나만 씀. 긴 툴팁은 360px에서 줄바꿈.
- 버튼 툴팁이 한 번 뜬 뒤 그 버튼에서 다시 뜨지 않던 문제 해결(공용 창 버튼·아이콘 버튼, Calc 기록 메모·긴 숫자). 타이머의 `running`에 값을 넣어 바인딩이 지워지던 것이 원인.
- 보조 글자(날짜, 개수, 꺼진 탭 등)가 불투명 유리에서 4.5:1에 못 미치던 문제 해결. `Look.soft`가 디자인의 옅기 순서는 두고 하한을 지킴. 어두운 유리의 강조색 글자(숲, 바다)도 색상을 유지한 채 명도를 올려 4.5:1.
- 얇은 유리의 받침판이 65% 근처에서 오히려 옅어지던 문제 해결. 80% 아래에서는 받침판이 유리를 80%까지 채움.
- 화면 낭독기가 버튼 안 글자를 따로 읽고, 닫힌 팝업·메뉴를 읽던 문제 해결(Qt 백엔드가 숨은 항목을 invisible로 표시). 행·입력 칸·메뉴 항목에 이름과 단축키 설명.
- 화면 낭독기가 연결되기 전에 잡힌 포커스를 알리지 않던 문제 해결(Qt 백엔드).
- Calc 팁 창에서 Tab이 뒤의 계산기로 빠져나가던 문제 해결. "시작 시 팁 보이기"에 키보드 포커스.
- 한국어 문구를 합쇼체로 통일.
- Calc 불투명도 단계 단추가 50%에서 더 내려가지 않던 문제 해결(공용 단계가 30%까지 내려가고 Calc는 50%에서 막음).
- 휴대폰 Memo·Clock 상단 막대가 데스크톱 크기(30 px)로 작던 문제 해결. 글자 200%에서 Memo 검색 칸과 Clock 탭 글자가 잘리던 문제 해결.
- Android TalkBack이 Calc에서 이름 없는 창 전체 영역을 읽던 문제 해결.
- Clock 뒤로 가기가 확인 창보다 페이지를 먼저 닫던 문제 해결. Calc 확인 창 바탕을 눌러도 닫히지 않던 문제 해결.

### 변경
- 휴대폰 상단 막대 단추를 Day 모양으로 통일: 쉴 때도 옅게 채운 44 px 원, 18 px 아이콘, 사이 2 px, 여는 것이 열려 있으면 강조색 채움. Todo·Memo·Clock이 Day와 같은 공용 `HeadButton`·`PhoneButton`을 씀. 데스크톱 Todo 좁은 창의 패널 단추도 Day의 28 px 단추와 같음.
- 기본 유리 불투명도를 다섯 앱 모두 0.9로 올림(이전 0.78~0.88). 보조·강조 글자가 유리 투명도를 따라 진해져 흰 바탕화면 위에서도 4.5:1.
- 데스크톱 다섯 앱의 토스트를 한 번에 하나만 표시. 새 토스트가 이전 것을 대신함. Memo는 목록·보드 창마다 뜨던 토스트를 마지막으로 쓴 창 한 곳에만 표시. 폰은 그대로 셋까지.
- Memo Android: "보드"를 "메모 묶음"으로 표기(`strings-android.tsv`). 데스크톱은 "보드" 유지.
- 문서 기본 언어를 한국어로 변경. 한·영 두 벌인 문서는 한국어가 기본 이름(`README.md`), 영어가 `-en`(`README-en.md`). 릴리스 노트는 `CHANGELOG.md`에서 추출, deb·rpm에 `README-en.md` 추가.
- `DEVELOP.md`, `CONTRIBUTING.md`의 한국어 문체를 "~다"체로 통일.
- 다섯 앱 일관성(docs/UX-GUIDELINES.md §11): 휴대폰 상단 막대(48 px, 공용 `PhoneButton`·`PhoneTitle`), 휴대폰 메뉴 손가락 크기, Calc 색 막대를 공용 `ColourBar`로, Day 동기화 아이콘을 구름으로, ≡ 메뉴의 같은 "정보" 페이지(`glasslet_shell::about`), 지우기 되돌리기 토스트 종류 통일.
- 문구 통일: 단축키 표기 `Ctrl+1`, "데스크톱 따라가기", "종료", "휴지통이 비었습니다.".

### 제거
- Snap 패키지 제외. 0.4.0 Snap은 실행되지 않았고(Qt 패키지에 딸려 온 jammy의 harfbuzz·Mesa가 gnome-42-2204의 것을 가림), strict Snap은 UNIM 입력기(한글·음성 입력)에 닿을 수 없음. 릴리스, `packaging/build.sh`, 업데이트 확인에서 Snap 삭제. 0.4.0 Snap의 데이터 옮기기는 README.md 참고.

## [0.4.0] 2026-12-11

Glasslet Day·Glasslet Todo 합류. 구글 계정 하나 또는 여럿으로 Suite 전체 동기화, 모든 앱에 오류 로그, 다섯 앱 모두 데스크톱 코드 그대로 Android 실행(앱마다 Suite 키로 서명한 APK를 릴리스에 첨부). macOS 패키지 없음, macOS는 소스 빌드.

0.3.0은 GitHub 릴리스 없이 지나감. 0.2.1에서 올라오는 경우 [CHANGELOG.md](CHANGELOG.md)의 0.3.0 항목도 참고. Memo·Clock, Calc의 새 이름과 폴더, `glasslet-suite` 패키지가 그쪽 내용.

확인 환경: 헤드리스 Linux 데스크톱, Windows 11 VM, Android 에뮬레이터. Windows 구글 로그인은 실제 계정으로 확인. 미확인: 실제 구글 계정 동기화 전반(계정 여럿 포함), 보드 메모 사이를 클릭으로 오가며 한글 입력, Windows의 보드 메모, Flatpak·Windows의 Memo "연결 프로그램", 실제 폰·태블릿 터치, 실제 데스크톱의 Snap 실행 화면.

### 추가

- **Glasslet Day**(`glasslet-day`): 구글 캘린더의 보기·키·마우스를 따르는 달력
  - 월·주·4일·일·목록 보기. 표처럼 읽히는 월 보기, 시간 격자에서 일정 끌어 옮기기와 늘려서 길이 조절
  - 구글 캘린더식 옆 막대: 만들기, 일정 있는 날에 점 찍히는 작은 달력, 캘린더별 체크. 좁은 창에서는 옆 패널로 접힘, 1일·4일 격자는 그대로
  - 예외 있는 반복, 빠른 추가, 음력 날짜, Clock 알림
  - 구글 캘린더·CalDAV 동기화. 마감일 있는 Todo 할 일을 달력에 표시, 그 자리에서 체크
- **Glasslet Todo**(`glasslet-todo`): 구글 태스크의 모양·키·마우스를 따르는 할 일 목록
  - 목록, 한 단계 하위 할 일, 정렬, 별표, Clock 알림, 되돌리기 되는 휴지통. 반복 설정은 아직 `glasslet-cli todo` 전용, 앱은 표시와 다음 날짜 넘기기만
  - 넓은 창: 체크한 목록을 한 보드에 열로 배치, 열 사이 끌어 옮기기. 좁은 창: 목록 하나와 옆 패널
  - 필터·검색은 지금 보이는 목록 대상
  - 구글 태스크 양방향 거울, Todo 자체 데이터는 Drive 동기화
- Day·Todo 공통: 설정·휴지통·도움말은 창 안 대화상자, F11 전체 화면, 옆 패널 단추는 패널 모양 아이콘. 스크립트용 `glasslet-cli day`, `glasslet-cli todo`.
- **구글 동기화**: 메모와 모든 앱 설정을 Drive 앱 데이터 폴더에 저장. 내장 클라이언트로 브라우저만 있으면 로그인, 모든 앱 설정에 같은 구글 칸. 로그인 뒤 브라우저 페이지도 앱의 언어·밝기·움직임을 따르는 유리 카드.
- **구글 계정 여러 개**: 그중 하나가 Drive 동기화 담당. 계정마다 자기 캘린더는 Day에, 자기 목록은 구글 태스크 거울에 추가.
- **Memo 공유**
  - Android: 공유 시트와 글 선택 메뉴의 "메모로"로 새 메모 생성. 메모 ⋮ 메뉴에서 다른 앱으로 보내기
  - Linux: 파일 관리자 "다른 앱으로 열기"로 `.md`·`.txt` 열기, `명령 | glasslet-memo --new -`로 파이프 입력을 새 메모로(이미 켜진 Memo에도 전달)
  - Windows: `.md`·`.txt` 파일의 "연결 프로그램" 목록에 Memo 등록
  - UTF-8 글과 마크다운만 수용. 공유한 원본 파일은 그대로
- Memo **보드 지우기**: 보드 메뉴나 목록에서 삭제. 메모가 든 보드는 두 번 확인, 메모는 보드와 함께 휴지통으로 가고 되돌리기 가능. 스크립트용 `glasslet-cli memo board list|delete`.
- 모든 앱에 **오류 로그**: 오류, 로그인·동기화 실패, 비정상 종료를 이 PC의 `logs/<앱>.log`(`%LOCALAPPDATA%\glasslet\logs`, `~/.local/state/glasslet/logs`)에 기록. 앱마다 최대 1 MB, 토큰·인증 코드·이메일 주소는 가림. 설정에 "로그 폴더 열기", 지난 실행이 비정상 종료했으면 알림.
- **Android**: Calc, Memo, Clock, Day, Todo를 데스크톱 코드로 빌드. 600 dp 이상 넓은 창(태블릿, 펼친 폴더블)에서 Day·Todo는 데스크톱 배치.
- **창 붙이기**: Suite 창을 옮기거나 크기를 바꾸면 가장자리가 화면 끝과 다른 Suite 창에 끌림. 10 px 틈에서 한 번 멈추고 더 밀면 맞붙음.
- 모든 앱 정보 화면에 "Made with Slint" 표시.
- [docs/PHILOSOPHY.md](docs/PHILOSOPHY.md): Suite가 지키는 것과 모든 앱의 공통 규칙.

### 변경

- Calc 결과 글꼴을 Glasslet LCD로 교체. DSEG(SIL Open Font License 1.1)를 바탕으로 같은 크기·간격에 맞춰 제작. 개인용으로만 무료이던 Digital-7 Mono 제거. 숫자 세로 위치는 새 글꼴 메트릭으로 계산해 이전과 같은 높이.
- 모든 패키지와 APK에 THIRD-PARTY-LICENSES.txt 포함. 앱에 든 글꼴, 아이콘, 데이터, Rust 크레이트의 고지문([docs/LICENSES.md](docs/LICENSES.md)). Calc 정보 화면에서 열람 가능.
- Memo 보드: 보드의 메모를 보드 창 안의 틀로 그림. 보드 하나가 작업 표시줄과 Alt+Tab에서 창 하나. 메모 위쪽 띠를 포함해 어디를 눌러도 그 메모가 앞으로.
- 구글 태스크 권한은 Todo만 요청. Calc, Memo, Clock은 Drive 앱 데이터 폴더만 요청해 로그인 때 묻는 항목 감소.
- Linux는 Slint Qt 백엔드로 실행. Windows는 winit 유지.
- 제목 단추 순서를 흔한 배치로: 최소화, 전체 화면, 닫기.
- 라이선스: Slint를 Royalty-free License 2.0으로 사용(README 참고).
- Android Calc도 다른 앱처럼 Suite 릴리스 키로 서명. 예전 시험 빌드로 깐 Calc는 먼저 지워야 하고 기록도 함께 삭제.
- 릴리스에서 macOS dmg 제외.

### 수정

- Windows: 구글 로그인, Calc 환율, 업데이트 확인의 서버 연결 복구. 시스템 TLS가 번들 루트 목록만 믿도록 설정돼 Windows가 모든 호스트를 거부하던 문제("unable to find any user-specified roots").
- Windows: 같은 버전 MSI 설치 시 기존 설치를 교체. 전에는 둘 다 남고 옛 프로그램이 계속 실행.
- Flatpak: 구글 로그인 토큰 유지(Secret Service 허용, `secret-tool` 포함).
- 모든 Suite 패키지(deb, rpm, Flatpak, Snap, MSI)에 빠져 있던 Day·Todo 포함.
- 시작할 때 다시 뜬 메모가 클릭 전에는 키(Ctrl+N, Ctrl+E 등)를 받지 않던 문제. 보드 위 메모도 마찬가지.
- Linux: 클릭 시 조합 중인 한글을 먼저 확정한 뒤 클릭 처리. 테두리 없는 창도 가장자리 끌어 크기 조절.
- Windows: 기호가 네모로 나오던 문제, 링크를 기본 브라우저로 열기.
- Android: 뒤로 가기로 닫았다 다시 연 앱에서 기호와 한글이 네모로 바뀌던 문제, 다시 열 때마다 메모리가 30 MB쯤 늘던 문제.
- 설정 이름표가 긴 값 옆에서 줄바꿈되던 문제.
- 마지막 위치의 화면이 사라진 창은 가장 가까운 화면으로 복귀. OpenGL이 안 돼도 Memo, Day, Todo, Clock 실행.

## [0.3.0] 2026-12-02

Glasslet Suite 첫 릴리스. Glasslet은 **Glasslet Calc**로 이름 변경, **Glasslet Memo**와 **Glasslet Clock** 첫 버전 합류. 모든 패키지에 Suite 전체(Calc, Memo, Clock, `glasslet-cli`) 포함, Clock이 하루 한 번 새 릴리스 확인.

확인 환경: 헤드리스 Linux 데스크톱. 미확인: X11의 Clock(트레이, 항상 위, 울림 창), 실제 소리와 알림, 켜 둔 채 GNOME 라이트/다크·동작 줄이기 설정을 바꿀 때 앱의 반응, Windows의 Memo와 Clock.

### 추가

- **Glasslet Memo** (`glasslet-memo`): 바탕화면의 유리 스티커 메모. 메모 하나가 평범한 `.md` 파일 하나
  - 라이브 보기: 렌더링된 md를 보면서 그 자리에서 한 줄씩 편집. `Ctrl+E`로 소스 보기. 제목, 목록, 체크박스, 인용, 코드, 링크, 표를 유리로 표현. 오른쪽 누름 메뉴에 *표 넣기*, 표 줄 끝에서 `Enter`로 줄 추가
  - 렌더링된 글의 여러 줄 선택, 소스 왼쪽 여백 클릭으로 줄 전체 선택
  - 목록: 모든 메모를 최신순으로 표시, 본문 일부·초성(`ㄱㅎ`로 `기현`)·작은 오타까지 검색. 여러 개를 골라 한꺼번에 열기·지우기
  - 보드: 작은 바탕화면처럼 보이는 하위 폴더, 그 안의 메모는 보드 안에 머무는 진짜 메모 창. 보드 여러 개를 각자 창으로 동시에 열기, 보드마다 틴트·불투명도·항상 위 따로. 메모를 보드 앵커에 끌어다 놓으면 보드로, 밖으로 끌면 바탕화면으로. 숨긴 메모를 버튼 하나로 다시 표시. 보드 메뉴는 보드 메모들 위에 자기 창으로
  - 되돌리기 되는 휴지통, 트레이 아이콘(창을 다 닫아도 Memo는 트레이에 남음), 자동 시작. 다른 편집기와 함께 써도 안전: 자기가 바꾸지 않은 파일은 다시 쓰지 않음
  - 메모 `…` 메뉴에 *알림 설정*: Glasslet Clock에서 울리고 Clock이 그 메모를 열어 줌
- **Glasslet Clock** (`glasslet-clock`): 트레이에 상주하는 유리 아날로그 시계
  - 개수 제한 없는 알람: 요일, n일·n주마다, 매월, 매년, 음력 날짜(1900~2050), 공휴일 건너뛰기
  - 타이머·스톱워치 여러 개 동시 실행, 랩 기록
  - 울림 창과 시스템 알림. 컴퓨터가 꺼져 있거나 잠든 동안 놓친 알람은 복귀 후 표시
  - 되돌리기 되는 알람 휴지통, 한국어·영어
- **`glasslet-cli clock`**: 여러 시간대 현재 시각, 음력 날짜와 공휴일, 알람, 타이머, 스톱워치, 한 번 울리는 알림을 스크립트에서 제어
- **업데이트**: Clock이 하루 한 번 새 릴리스 확인(설정: *매일 업데이트 확인*, *지금 업데이트 확인*). '예'를 누르면 MSI는 그 자리에서 업데이트(Calc·Memo는 닫혔다 다시 열림). deb·rpm도 업데이트(Linux는 비밀번호 확인, Clock은 재시작, Calc·Memo는 다음 실행 때 새 버전). Flatpak·Snap은 받을 파일과 설치 명령 안내. '아니요'를 고른 버전은 다시 묻지 않음. 받은 파일은 릴리스의 `SHA256SUMS`로 검증
- 모든 앱에 **라이트 룩**: 바탕화면 라이트/다크를 따르거나 앱마다 라이트·다크 고정(`Alt+D` 또는 설정 페이지)
- **움직임**: 상태가 바뀔 때마다 짧고 부드러운 전환, 시간 값은 모든 앱 공통. 바탕화면이 동작 줄이기를 원하면 이동·미끄러짐을 멈추고 페이드만 유지
- **키보드**: `Tab`으로 모든 버튼에 접근, 포커스 테두리 표시. 모든 창에서 `Esc`·`F1` 동작. 모든 메뉴에 단축키 표시. 오른쪽 누름 메뉴, Calc 뒤로 가기 기록, 스크롤 바 추가
- Memo·Clock 아이콘(앞으로 나올 Day·Todo 것 포함), Suite 틴트 적용

### 변경

- Glasslet을 **Glasslet Calc**로 이름 변경, Glasslet Suite의 첫 앱. 명령은 `glasslet-calc`, 앱 ID는 `io.github.from104.glasslet.calc`(`/usr/bin/glasslet`은 한 릴리스 동안 링크로 유지). 옛 ID로 만든 작업표시줄 고정은 다시 만들어야 할 수 있음.
- 패키지: 형식마다 Suite 패키지 하나, GitHub 릴리스에만 게시(스토어 없음). deb·rpm은 `glasslet-suite`(`glasslet` 대체), Flatpak은 `io.github.from104.glasslet`, Snap은 `glasslet`(0.2와 같은 이름이라 0.2 위에 설치, 설정 유지), Windows는 0.2를 대체하는 MSI. AppImage와 Windows setup.exe 폐지. 서명 없는 패키지라 Windows에서 처음에 '알 수 없는 게시자' 경고.
- 설정·기록·환율 위치를 설정 폴더 안 `calc/`로 이동(`~/.config/glasslet/calc/`, `%APPDATA%\glasslet\calc\`). 첫 실행 때 0.2 파일을 복사하고 원본은 그대로 둬 0.2도 계속 사용 가능.
- 내부: 창 부품(타이틀 바, 메뉴, 유리 바, 대화상자, 토스트)과 플랫폼 코드를 공용 crate `glasslet-ui`, `glasslet-shell`로 이동. 겉모습과 동작은 그대로.
- Calc·Memo 공통 틴트 여섯 가지: 가을, 숲, 진달래, 자수정, 바다, 회색. 저장된 옛 틴트는 여섯 중 가장 가까운 것으로 변환, 고대비 틴트 폐지.
- 세 키 조합 폐지: Calc 변환 숫자 복사·붙여넣기는 `Alt+C`, `Alt+V`, `Alt+Insert`, 진법 표시 위치는 `Ctrl+\`, 모드 전환은 `Ctrl+PgUp`/`Ctrl+PgDn`. Memo 체크박스는 `Ctrl+L`.
- 타이틀 바를 누르면 열린 팝업 전부 닫기, `Esc`는 편집·검색 종료보다 팝업 닫기가 먼저. 빨간 '예'는 지우기와 초기화에만.
- 토스트는 한 일을 알리고 방해되지 않게 비켜남. 버튼은 28 px 이상, 툴팁 포함.
- Calc: 기록 지우기 되돌리기, 보내지 않은 수식 유지, 언어를 따르는 날짜, 제목과 SHIFT/LOCK 번역. 유리 불투명도 50 % 이상.
- Super 키를 Alt로 받던 동작 제거.

### 수정

- 바탕화면 고정 키(sticky) Ctrl·Alt가 모든 앱에 전달(앱 자체 고정 키는 없음).
- Linux(XIM): 조합 중인 한글이 첫 낱말 뒤에도 줄 안에 표시, 한글 바로 뒤에 친 Enter·Tab·화살표 등의 키가 앱에 전달.
- Windows UNIM: 한글이 아닌 글자가 사라지고 입력이 멈추던 문제.

## [0.2.2] 2026-11-29

### 변경

- QCalc와 같은 창 크기 제한: 최소 400 × 604, 최대 화면 너비의 1/2 × 높이의 2/3(세로 화면은 2/3 × 1/3)
- 기록: ⋮와 메모 버튼은 마우스를 올린 기록에만 표시

### 수정

- Windows: 시스템 언어를 못 읽어(Windows에는 `LANG` 없음) 늘 영어로 시작하던 문제, 사용자 로케일을 읽도록
- Windows: 기록 시간이 UTC로 나오던 문제, 로컬 시간으로
- Windows: ⌫, ⇧, ⇪, ✕, 즐겨찾기 별이 안 보이던 문제(글꼴에 없음), 직접 그려서 표시
- Linux(XWayland): 창 크기 조절 중 깜빡임. 창 관리자가 새 프레임을 기다리도록 처리(vendor winit에 X11 프레임 동기화 추가)
- 앱을 닫을 때의 창 크기·위치로 다시 열기. 바뀌면 2초마다 저장해 강제 종료·로그아웃에도 거의 유지(위치는 네이티브 Wayland 제외)
- Windows: 창 끝을 끄는 동안에도 좁은 ↔ 넓은 창 전환 효과 표시(Windows 크기 조절 중 16ms마다 애니메이션 진행)

## [0.2.1] 2026-11-28

### 변경

- 아이콘: QCalc의 키 네 개(+, M², $, C)를 유리판 위에 올린 모양
- ≡를 타이틀 바 맨 왼쪽으로 옮겨 창 메뉴로: 최소화와 창 닫기가 맨 위, 그 아래 모드·화면·팁·도움말·정보, 항목마다 한 줄
- 테마와 투명도를 타이틀 바 버튼 하나 아래 작은 바로 이동. 테마 목록은 그 아래 하위 메뉴
- 항상 위는 최소화 옆의 핀, 켜면 테마 색. 토스트 없음

### 추가

- 창의 빈 곳이나 타이틀 바를 끌어 창 이동. 끄는 동안 주먹 모양 커서

### 수정

- Windows에서 받은 소스로는 짧은 팁을 읽지 못하던 문제(CRLF 줄 끝)

## [0.2.0] 2026-11-27

QCalc 0.13.7의 모든 기능을 Rust와 Slint로 다시 구현.

### 추가

- 패키지: deb, rpm, AppImage, Flatpak, Snap, Windows MSI와 setup.exe, macOS dmg(`packaging/build.sh`와 릴리스 워크플로), 앱 아이콘
- 다섯 가지 계산기: 계산, 단위(16개 분류, 175개 단위), 환율(340개 통화; Frankfurter, 실패 시 fawazahmed0과 jsDelivr; 오프라인은 내장 환율), 진법(2·8·10·16진수, 워드 크기, 비트 연산), 수식(자체 파서, 함수 26개, `@`와 `$`)
- QCalc 시프트 층(`'` 한 번, 두 번 누르면 잠금), 상수, 메모리(MS MR MC M+ M− M× M÷), 빠른 키(×10, +5 …)
- 계산 기록 100개: 로컬 시간, 메모, 검색과 일치 부분 강조, 기록 메뉴(메모·결과·숫자·시간·수식 복사, 칸에 불러오기, 실행취소 되는 삭제), CSV 내보내기·가져오기
- QCalc와 같은 결과 칸: 숫자 위 직전 계산, 대기 중인 연산자 아이콘, 메모리를 3초 보여 주는 메모리 칩, 칸마다 복사·붙여넣기 메뉴, Ctrl(+Shift)+C/V와 Insert 키
- 키: 길게 누르면 반대 층 실행, 실행한 기능 툴팁, 마우스를 올리면 단축키 툴팁, 못 쓰는 키 알림
- 완료·오류·실행취소 포함 경고 토스트. 기록 삭제·가져오기·초기화 전 예/아니오 확인
- 설정: 색조, 숫자 형식(자릿수 묶기, 3·4자리, 소수 자릿수)을 모드별 또는 공통으로, 키 위 시프트 표시, 0에서 시작, 화면 전환, 언어, 항상 위, 내보내기, 가져오기, 초기화
- 시작 시 짧은 팁(QCalc 팁 15개), F1 도움말, F2 정보, F3 설정, F4 기록, F5 팁, Esc로 화면 닫기
- 자체 타이틀바를 가진 테두리 없는 반투명 창, 색조 13가지(Glasslet 4가지와 유리로 옮긴 QCalc 테마 9가지), 투명도 슬라이더
- 좁은 화면과 넓은 화면(660px 이상), QCalc 화면 전환, 메뉴·대화상자·툴팁·토스트 페이드
- 한국어·영어. 단위·통화 이름은 10개 언어
- 모든 컨트롤에 화면 낭독기용 이름, 계산이 끝나면 라이브 리전으로 결과 알림
- QCalc 설정 JSON과 기록 CSV 읽기·쓰기

### 변경 (QCalc와 다른 점)

- Esc는 QCalc처럼 화면만 닫고 계산은 유지. 지우기는 Delete
- 키 크기를 따라 커지는 키 글자
- 주 숫자는 테마 색, 보조 숫자는 흰색
- Wayland 세션에서는 항상 위를 위해 XWayland로 실행(`GLASSLET_WAYLAND=1`이면 네이티브 Wayland)

### 수정 (옮겨 오지 않은 QCalc 버그)

- `5 × %`가 상관없는 기록을 지우던 문제
- 음수의 홀수 제곱근(`-8 ⁿ√ 3`)이 NaN이던 문제, −2로
- `tan 90°`가 아주 큰 수를 내던 문제, "결과가 정의되지 않음" 알림으로
- 진법 접두사가 한 칸씩 밀려 있던 문제(QCalc), `0b` `0o` `0x`로
- 삭제 두 개를 순서와 다르게 되돌릴 때 기록이 제자리로 돌아가지 않던 문제
