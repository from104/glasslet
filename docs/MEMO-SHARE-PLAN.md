# Memo 공유 받기 계획 (초안, 2026-12-10)

다른 앱의 글·파일·선택한 글을 Memo로 보내 새 메모를 만든다. agy와 함께 짰다.

**1차 구현됨 (2026-12-10).** 기현님이 여섯 결정을 추천대로 정했다. 2차 이후는 ROADMAP.md "공유, 첫 단계 이후".
- core `glasslet_memo_core::share`: 규칙, 명령줄(`from_args`), 받은편지함 명령(`Incoming` ↔ JSON).
- 데스크톱: `glasslet-memo --new [-|글] [--title 제목]`, `--import 파일…`. 두 번째 실행은 받은편지함(`instance::send`)으로 넘기고, 첫 실행도 자기 받은편지함에 넣어 틱이 만든다. 받지 못한 것은 목록을 띄워 토스트로 알린다.
- Android: `Share.java`(투명 액티비티)가 `files/memo/inbox/`에 JSON을 쓴다. 공유는 Memo를 열고, 글 선택 메뉴는 원래 앱에 남아 "메모로 보냈습니다."만 띄운다(메모는 Memo가 다음에 돌 때 만들어진다). 파일 이름은 `name`으로 넘겨 core가 제목을 정한다.
- Windows "보내기(SendTo)"는 뺐다: 컴퓨터 전체 설치(MSI)는 사용자별 SendTo 폴더에 바로가기를 제대로 둘 수 없다(관리자·SYSTEM 계정에 생김, ICE91). "연결 프로그램"만 넣었다. 2차.
- 보내기: 휴대폰 메모의 ⋮ 메뉴와 목록 길게 누르기 메뉴의 "공유"(Calc와 같은 `share_text`).
- 잠긴 메모: Memo에는 잠금 기능이 없어 해당 없다.

## 지금 상태
- 어느 플랫폼에도 **받기**는 없다. Android는 내보내기(`Helper.shareText`, `ACTION_SEND`)만 있다. `MOBILE-DESIGN.md`에 "공유 받기(text/plain): Memo '메모로', Todo '할 일로'" 계획만 있다.
- 데스크톱 Memo는 단일 인스턴스다. 두 번째 실행이 `glasslet_shell::instance::send`로 `open`·`show` 명령을 넘기고 끝난다. 여기에 `new`를 더하면 된다.
- `glasslet-cli memo new`는 stdin을 받는다.

## 원칙
- 각 OS가 이미 주는 길에만 붙는다. 앱 안에 전역 단축키나 공유 창을 만들지 않는다(앱 규칙: 시스템 기능이 앱에 닿게 한다).
- 받은 것을 메모로 바꾸는 규칙은 `glasslet-memo-core` 한 함수에 둔다. GUI, CLI, Android가 모두 이 함수를 부른다.
- 묻는 창 없이 바로 저장하고, 실수는 기존 휴지통·되돌리기로 푼다(입력 부담 최소).

## core 규칙
| 항목 | 규칙 |
|---|---|
| 입력 | `title_hint`, `body`, `filename_hint`, `board`, `source` |
| 제목 | 명시 제목(`EXTRA_SUBJECT`, `--title`) → `.md`의 첫 `# ` 줄 또는 확장자 뺀 파일 이름 → 본문 첫 줄(80자) → 날짜·시각 |
| 링크 공유 | 제목 힌트 + 본문이 URL 하나면 제목 = 힌트, 본문 = URL |
| 형식 | 1차는 `text/plain`·`text/markdown`(.txt·.md)만. 그 밖은 "글과 마크다운 파일만 받을 수 있습니다." |
| 크기·인코딩 | 1 MiB까지, UTF-8만. BOM 제거, CRLF → LF |
| 이름 겹침 | 덮어쓰지 않고 늘 새 메모 |
| 동기화 | 보통 메모 만들기 경로를 타므로 드라이브 동기화는 그대로 |

## 플랫폼별 길
### Android (1차)
- `ACTION_SEND`(text/plain, text/markdown; `EXTRA_TEXT`, `EXTRA_SUBJECT`, `EXTRA_STREAM`의 글 파일) 라벨 "메모로".
- `ACTION_PROCESS_TEXT`: 다른 앱에서 글을 고르면 메뉴에 "메모로". 복사·앱 바꾸기·붙여넣기가 한 번 누르기로 준다.
- 보이지 않는 `ShareReceive` 액티비티(Java, `ReminderOpen`과 같은 방식)가 `filesDir/share-inbox/`에 JSON 한 개를 임시 파일 → rename으로 쓰고 NativeActivity를 연 뒤 끝난다. Rust가 시작할 때와 돌아올 때 이 폴더를 비운다. 인텐트를 직접 넘기지 않으니 최근 앱에서 다시 열어도 두 번 만들어지지 않는다.

### Linux (1차)
리눅스에는 공유 시트가 없다. 대신 시스템이 주는 길 셋:
1. **"다른 앱으로 열기"**: `.desktop`에 `MimeType=text/plain;text/markdown;`와 `Exec=glasslet-memo --import %F`. GNOME·KDE·Thunar 파일 관리자 모두에서 되고, 기본 편집기는 바꾸지 않는다. 원본은 건드리지 않고 내용을 복사해 새 메모로. Flatpak은 문서 포털이 파일을 넘겨준다.
2. **파이프**: `명령 | glasslet-memo --new -`. 데스크톱 설정의 사용자 단축키에 한 줄을 걸면 선택한 글을 보낼 수 있다.
3. **단일 인스턴스 `new` 명령**: 두 번째 실행이 읽고 검사한 뒤(1 MiB) 실행 중인 Memo에 `{"v":1,"cmd":"new",…}`로 넘긴다. 꺼져 있으면 켜면서 만든다.

**선택한 글 주의:** `wl-paste --primary`는 sway·KDE에서는 되지만 **GNOME Wayland와 Flatpak에서는 안 된다**(남의 선택을 뒤에서 읽는 길이 없다). 그래서 GNOME용 "선택한 글을 메모로"는 2차에서 따로 본다. 후보는 단축키로 Memo를 앞에 띄운 뒤 초점을 가진 창으로 클립보드를 읽는 방식이다(이때는 사용자가 먼저 복사해야 한다).

### Windows (1차)
- ~~MSI가 `SendTo`에 바로가기~~: 2차로 미룸(위 참고).
- `Applications\glasslet-memo.exe\SupportedTypes`에 .md·.txt: "연결 프로그램" 목록에만 나온다.
- Share 계약은 MSIX 앱 전용이라 뺀다.

## 메모를 다른 앱으로 보내기 (내보내기 공유)
지금 Memo에는 없다. Calc만 Android 공유 창으로 내보낸다(`java::share_text` → `Helper.shareText`, 20만 자까지).
- **Android (1차에 함께):** 메모 메뉴(⋮)와 목록 길게 누르기 메뉴에 "공유". 이미 있는 `share_text`를 그대로 쓴다. 제목은 `EXTRA_SUBJECT`, 본문은 md 원문. .md 파일로 보내기는 2026-12-13에 들어감("파일로 공유", AndroidX 없는 자체 `ShareFiles` 제공자).
- **Windows (2차 후보):** 설치형 Win32 앱도 시스템 공유 창을 띄울 수 있다(`IDataTransferManagerInterop::ShowShareUIForWindow`). 손이 드는 만큼 2차.
- **Linux:** 공유 창이 없다. 이미 있는 복사와 파일 내보내기를 쓰고, 2차에서 메일로 보내기(포털 OpenURI로 `mailto:`)를 볼 수 있다.

## 단계
| 단계 | 범위 |
|---|---|
| 1차 | Android 메모 "공유" + core 함수 + CLI `--new -`·`--import` + 단일 인스턴스 `new` + Android `SEND`·`PROCESS_TEXT` + Linux `.desktop` + Windows SupportedTypes(연결 프로그램) |
| 2차 | GNOME에서 선택한 글 보내기, Android `SEND_MULTIPLE`(2026-12-13 완료), Dolphin 서비스 메뉴, Todo "할 일로"(2026-12-13 완료, `glasslet_todo_core::share`, `glasslet-todo --add`) |
| 보류 | 그림·PDF 같은 첨부(메모 첨부 저장소 설계가 먼저), Windows Share 계약 |

## 시험
- core 단위 시험: 제목 규칙, BOM·CRLF, 1 MiB 넘음, UTF-8 아님, 이름 겹침.
- 헤드리스 sway(`tools/iso/iso.sh` 안): Memo 켜짐·꺼짐 각각 `printf '제목\n본문' | glasslet-memo --new -`, `--import a.md b.txt`, 창이 하나뿐인지. `desktop-file-validate`.
- 에뮬레이터: 꺼짐·켜짐 각각 `am start -a android.intent.action.SEND -t text/plain --es android.intent.extra.TEXT …`, `PROCESS_TEXT`; 최근 앱에서 다시 열어 두 번 안 생기는지; 그림 MIME·큰 글에서 안내만 나오고 죽지 않는지.
- Windows VM: 한글·빈칸 든 파일 이름으로 보내기·연결 프로그램.

## 기현님께 여쭐 것
| # | 결정 | 추천 |
|---|---|---|
| 1 | 받은 메모를 둘 곳: 맨 위 / 전용 "받은 글" 보드 / 마지막 연 보드 | 맨 위(나중에 설정으로) |
| 2 | Android에서 글을 골라 "메모로" 했을 때: Memo를 열어 보여 주기 / 원래 앱에 남고 "메모에 넣었습니다." 알림만 | 원래 앱에 남기(여러 문장 모으기 편함) |
| 3 | 링크 공유: URL만 / `[제목](URL)` | URL만 |
| 4 | UTF-8이 아닌 파일(EUC-KR): 거부 / 추정해서 바꾸기 | 1차는 거부 |
| 5 | 파일 여러 개: 하나씩 새 메모(최대 10개) / 하나만 | 하나씩, 10개까지 |
| 6 | GNOME에서 선택한 글 보내기를 1차에 넣을지 | 2차 |
