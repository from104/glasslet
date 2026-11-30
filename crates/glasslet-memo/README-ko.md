# Glasslet Memo

[English](README.md)

바탕화면에 붙이는 유리 스티커 메모예요. [Glasslet Suite](../../README-ko.md)의 앱이에요. 0.1 버전, 만드는 중이에요.

메모 하나가 작은 유리 창 하나이고, 다시 켜도 놓아둔 자리에 그대로 있어요. 메모는 평범한 `.md` 파일, 보드는 폴더라서 아무 편집기나 Obsidian, git, `cat`으로도 열려요.

## 주요 기능

- **바탕화면의 메모.** 창마다 위치, 크기, 색조, 항상 위를 모니터별로 기억해요. 위쪽 띠에 `+`(새 메모), 고정, 색조·투명도 바, `…`, `×`(숨김, 삭제 아님)가 있어요.
- **라이브 보기.** 메모는 렌더된 md로 보이고, 그 자리에서 줄 단위로 고쳐요. `Ctrl+E`로 원문을 봐요. 제목, 목록, 체크박스, 인용, 코드, 링크, 표를 유리로 그려요.
- **목록.** 모든 메모를 최근 순으로 보여 주고, 글자 일부, 초성(`ㄱㅎ`으로 `기현`), 작은 오타로도 찾아요. `Ctrl`이나 `Shift`로 여럿을 골라 한꺼번에 열거나 지워요.
- **보드.** 보드는 하위 폴더이고, 코르크판에 카드로 펼쳐 보여요(확대·축소). *보드에 넣기*는 파일을 그 폴더로 옮기고, *바탕화면으로 옮기기*는 되돌려요.
- **휴지통.** 지우면 휴지통으로 가고, 되돌리기 토스트와 `Ctrl+Z`로 되살려요. 휴지통 화면에서도 복원해요.
- **다른 편집기와 함께 써도 안전.** 바꾸지 않은 파일은 다시 쓰지 않고, 다른 프로그램이 파일을 바꾸면 알아채요.
- **색조 7가지**, 트레이 아이콘(창을 다 닫아도 트레이에 남아요), 한국어와 영어.

메모에는 이름이 없어요. 파일 이름은 ID예요. *다른 이름으로 저장*은 이름 붙은 사본을 만들어요.

## 단축키

| 메모에서 | | 목록에서 | |
|---|---|---|---|
| `Ctrl+N` | 새 메모 | `/`, `Ctrl+F` | 검색 |
| `Ctrl+E` | 원문 ↔ 렌더 | `↑` `↓`, `Enter` | 고르기, 열기 |
| `Ctrl+B` `Ctrl+I` `Ctrl+T` | 굵게, 기울임, 취소선 | `Home` `End` `PgUp` `PgDn` | 건너뛰기 |
| `Ctrl+K` | 링크 | `Ctrl+클릭`, `Shift+클릭` | 여럿 고르기 |
| `Ctrl+L` | 체크박스 | `Ctrl+A` | 모두 고르기 |
| `Ctrl+1` … `Ctrl+3` | 제목 | `Delete` | 지우기 |
| `Ctrl+W` | 메모 숨기기 | `Ctrl+Z` | 지운 것 되돌리기 |
| `Ctrl+D` | 메모 지우기 | `Esc` | 뒤로 |
| `Ctrl+F` | 메모 검색 | | |
| `Esc`, `F1` | 팝업 닫기, 도움말 | | |

표: 우클릭 메뉴 *표 넣기*(3열 빈 표). 행 끝에서 `Enter` = 다음 행, 비어 있는 마지막 행에서 `Enter` = 표 끝.

렌더된 글에서: 누르면 그 자리에서 편집, 끌면 줄을 넘어 글자 선택, 왼쪽 여백을 누르거나 끌면 줄 단위 선택, `Shift+클릭` 선택 넓히기, `Ctrl+A` 전부, `Ctrl+C` 원문 md로 복사, `Esc` 선택 풀기, `Ctrl+클릭` 링크 열기.

보드에서: `Ctrl+N` 새 메모, `Ctrl+F` 검색, `Ctrl+=` `Ctrl+-` `Ctrl+0` 확대·축소·원래대로, `F1` 도움말.

## 실행

```sh
cargo run --profile fast -p glasslet-memo
cargo run --profile fast -p glasslet-memo -- --list   # 목록도 함께 열기
```

메모는 `~/.local/share/glasslet/memo/`에 있어요(Windows는 `%APPDATA%\glasslet\memo`, macOS는 `~/Library/Application Support/glasslet/memo`). `GLASSLET_MEMO_DIR`나 설정으로 옮길 수 있어요. 창 위치와 설정은 `~/.config/glasslet/memo/`에 있어요. 앱만 쓰는 정보(카드 위치, 색조, 휴지통)는 md 파일 옆 숨은 `.glasslet/` 폴더에 둬요.

Linux에서는 창 위치를 되살리려고 XWayland로 돌아가요. X11에서 확인했고, GNOME, KDE, Windows 실기는 아직 확인하지 않았어요.

로직은 [glasslet-memo-core](../glasslet-memo-core/README.md)에 있어요. 설계: [MEMO-DESIGN.md](../../docs/MEMO-DESIGN.md).
