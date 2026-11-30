# Memo 렌더 보기: 선택과 WYSIWYG 분석

2026-12-01. 질문 두 가지:
1. 렌더 모드에서 글자를 왜 선택할 수 없나, 근본 해결은 무엇인가.
2. Slint로 렌더 모드에서 바로 편집하는 WYSIWYG가 가능한가.

근거 표시: **[소스]** = Slint 1.19.1 소스(`~/.cargo/registry/.../i-slint-*-1.19.1`)를 직접 읽음, **[실측]** = 헤드리스 sway에서 실행해 봄, **[추정]** = 확인 안 함. Slint 1.19.1은 지금 crates.io 최신이다.

## 1. 지금 구조

- 렌더 보기는 `MdView`(`crates/glasslet-memo/ui/parts.slint:38`)가 그린다. md를 줄(블록) 단위 `MdLine`으로 나눠(`src/view.rs`), **줄마다 별도의 `StyledText`** 하나(`parts.slint:229`)를 둔다. 표 칸은 칸마다 `StyledText`(`:195`), 코드 블록은 `Text`(`:215`).
- 라이브 보기(기본)와 auto 보기에서는 그 `StyledText` 위에 줄 크기의 `TouchArea`가 덮여 있다(`:238`, 표는 `:208`). 누르면 그 줄이 원문 `TextInput`으로 바뀐다(`:80`).
- 원문 보기(Ctrl+E)는 문서 전체가 `TextInput` 하나라 선택·되돌리기가 다 된다.

## 2. 렌더 모드에서 선택이 안 되는 이유 (세 겹)

| # | 원인 | 근거 |
|---|---|---|
| 1 | `StyledText`에 `selectable`을 켜지 않았다. Slint 1.19에는 `selectable`, `has-selection`, `copy()`, `select-all()`, `set-selection-offsets()`가 있다(드래그 선택, 더블클릭 단어, 세 번 클릭 문단, Ctrl+C·Ctrl+A). 코드 블록의 `Text`에는 선택 기능이 아예 없다. | [소스] `i-slint-compiler/builtin_elements.rs:1286-1314`, `i-slint-core/items/text.rs:254, 441-470, 645-720` |
| 2 | 라이브·auto 보기에서는 줄 위를 덮은 `TouchArea`가 모든 누름을 가져간다. 그래서 `selectable`을 켜도 누르면 편집으로 들어가고 끝난다. | [실측] 라이브 보기에서 `selectable: true`로 바꿔 드래그 → 선택 없이 그 줄이 편집 상태가 되고 커서는 줄 끝에 감 |
| 3 | Slint의 선택은 **요소 하나 안에서만** 된다. 누르는 순간 그 요소가 포커스를 가져가고 다른 요소의 선택은 지워진다. 줄마다 `StyledText`가 따로라서 **줄을 넘는 선택은 구조적으로 불가능**하다. | [소스] `text.rs:463-476`(FocusOut에서 선택 지움). [실측] 렌더 보기에서 둘째 줄까지 드래그해도 첫 줄 안에서만 선택됨 |

[실측] 렌더 보기(덮개 없음)에서 `selectable: true` 한 줄만 바꾸면 한 줄 안의 드래그 선택이 바로 된다(FemtoVG). 선택 색은 테마 기본 보라색이라 `selection-background-color`를 틴트 색으로 맞춰야 한다.

덧붙여 알아 둘 Slint 동작:
- `StyledText`는 **드래그 없는 클릭도 받아 버린다**(`Released` → `EventAccepted`, `text.rs:406-412`). 바깥 `TouchArea`는 그 클릭을 못 본다. 다만 이미 쓰는 `on_winit_window_event`(`main.rs:373`)는 Slint보다 먼저 원시 포인터 이벤트를 보므로, 그 자리에서 클릭과 드래그를 구분할 수는 있다. [소스, agy 지적]
- **선택 표시는 포커스와 무관하다.** `set-selection-offsets()`로 정한 선택은 포커스가 없어도 그려진다(`text.rs:567-602`). 포커스가 빠질 때 지워지는 것은 마우스로 포커스를 가졌던 그 요소뿐이다. 그래서 **여러 줄의 `StyledText`에 동시에 선택을 칠할 수 있다.** 줄을 넘는 선택에서 빠진 것은 "포인터 아래 글자 위치"뿐이다. [소스, agy 지적, 실측은 아직]
- `StyledText`에는 `has-focus`가 없다. 선택하려고 누르면 메모의 `keys` 포커스가 빠져 `memo.slint:190`의 포커스 판단과 우클릭 복사(`main.rs:397`, `memo.slint:122-130`)가 이 선택을 모른다. S1을 할 때 같이 고쳐야 한다. [소스, agy 지적]
- 누르면 포커스가 그 `StyledText`로 간다. 처리하지 않는 키(Ctrl+E, Esc 등)는 부모로 올라가는 것으로 안다. [추정, 시험 필요]
- 소프트웨어 렌더러(대체 경로)는 글꼴이 parley 배치일 때만 선택이 된다. [소스] `i-slint-renderer-software/lib.rs:1053`
- 클릭한 글자 위치(byte offset)를 알려 주는 공개 속성·콜백이 없다. 내부에는 `byte_offset_under_cursor`가 있다. [소스]

## 3. Slint로 WYSIWYG가 되나

여기서 WYSIWYG = 표시 기호(`**`, `#` 등)를 숨긴 채 꾸며진 글자 위에서 바로 커서를 두고 입력하는 것(Typora·Notion 방식).

**결론: Slint 1.19의 공개 요소로는 안 된다.** 이유:
- 편집 가능한 요소는 `TextInput` 하나뿐이고, 글꼴·크기·색이 요소 전체에 하나다. 글자 구간마다 굵게·크기를 다르게 할 수 없다. [소스] `builtin_elements.rs:2420` 근처
- Slint 안에서 한글 IME 조합(preedit)을 받는 요소는 `TextInput`뿐이다(`text.rs:1532-1601`, `input_items.rs:676-678`). winit 창에서 `set_ime_allowed`와 `WindowEvent::Ime`를 직접 받는 길은 있다(`unstable-winit-030`, 이미 켜 둠). 그래도 그러면 커서·선택·조합 표시·되돌리기를 모두 직접 짜는 자체 편집기가 된다. [소스, agy 지적]
- Rust에서 새 네이티브 요소(직접 그리고 입력 받는 요소)를 만드는 공개 API가 없다. [알려진 사실, 이번에 다시 확인하지는 않음]

그래서 가능한 길은 셋뿐이다.

| 길 | 내용 | 판단 |
|---|---|---|
| W1. 줄 단위 라이브 보기(지금) | 렌더된 채로 두고 누른 줄만 원문으로 편집. 옵시디언 라이브 프리뷰와 같은 방식. | **현실적 상한.** 아래 S2로 "누른 글자 자리에 커서"까지 오면 체감은 WYSIWYG에 가깝다. |
| W2. Slint를 고쳐 서식 있는 `TextInput`(rich TextInput)을 만든다 | Slint 내부 글자 배치는 이미 parley라 구간 서식 배치 자체는 가능. 커서 이동·선택·IME·되돌리기를 서식 구간과 함께 다시 짜야 한다. | 근본적이지만 **며칠~몇 주 단위**의 Slint 포크 유지 부담. 업스트림이 받아 줄지 모름. 지금 추천하지 않음. |
| W3. 투명 `TextInput`을 서식 렌더 위에 겹치기 / 숨은 `TextInput`을 IME 대리로 쓰고 직접 그리기 | 굵게·제목 크기에서 글자 폭이 달라져 커서가 어긋난다. 숨은 입력칸은 우회책. | **안 함.** 우회책이고 Glasslet 원칙("대체물 대신 진짜를 고친다")에 어긋남. |

## 4. 선택 문제의 해결 선택지

| 선택지 | 무엇을 | 해결 범위 | 비용 |
|---|---|---|---|
| S1. `selectable` 켜기 + 렌더 보기 선택 색 | `MdView`의 `StyledText`에 `selectable: true`, 틴트 선택 색. 코드 블록 `Text`도 `StyledText`(코드 서식)로. | **렌더 보기**에서 한 줄 안 선택·복사. 라이브·auto는 덮개 때문에 그대로. | 작음(1시간 안) |
| S2. Slint에 "클릭 위치" API 추가 (업스트림 PR + 그동안 `[patch.crates-io]`로 포크 고정) | `StyledText`에 `clicked(byte-offset)` 콜백(또는 `cursor-position-byte-offset` 출력 속성). 그러면 덮개 `TouchArea`를 없애고 "클릭 = 그 글자 자리에서 편집, 드래그 = 선택"이 된다. 렌더 글자 위치 → 원문 위치 변환은 `memo-core/md.rs`에서(테스트로 고정). | **라이브 보기**에서도 선택, 그리고 **누른 자리에 커서**(지금은 줄 끝). WYSIWYG 체감의 핵심. | 중간(Slint 쪽 수십 줄 + 우리 쪽 변환·테스트. 반나절~하루) |
| S3. 줄을 넘는 선택 = 설계대로 왼쪽 여백 블록 선택 | MEMO-DESIGN §89: 왼쪽 반 글자 여백 누름 = 블록 선택, 드래그 = 여러 블록, 복사하면 **원문 md**. 아직 렌더 보기에는 없다(원문 보기에만 있음). | 줄을 넘는 선택·복사(블록 단위). 글자 단위로 여러 줄을 고르려면 Ctrl+E 원문 보기. | 중간(우리 코드만) |
| S4. 여러 줄을 `StyledText` 하나로 묶기 | 문단·목록이 이어진 구간을 한 요소로. | 일부만. `StyledText`는 제목 크기·체크박스·인용·표를 못 그려서 거기서 끊긴다. [소스] `i-slint-common/styled_text.rs:345-369` | 렌더 모양이 달라짐. 추천 안 함 |
| S5. 줄을 넘는 글자 선택 (agy 제안을 다듬음) | 렌더 영역 전체에 포인터 처리 하나. 포인터 아래 (줄, 글자 위치)를 구해 걸친 모든 줄의 `StyledText`에 `set-selection-offsets()`로 선택을 칠하고, 복사는 Rust가 원문 md 구간으로. 클릭이면 그 글자 자리에서 편집 시작. 글자 위치를 구하는 법은 둘: (a) S2의 Slint PR에 `byte-offset-at(x, y)` 함수를 넣는다(Slint와 같은 배치라 어긋남 없음). (b) 포크 없이 Rust에서 parley로 같은 배치를 다시 계산한다(글꼴·줄바꿈이 Slint와 조금만 달라도 어긋남). | **완전한 해결**: 줄을 넘는 글자 선택 + 누른 자리 커서 | 중간~큼. (a)가 정확, (b)는 어긋남 위험 |

## 5. 추천

**W1(줄 단위 라이브 보기)를 WYSIWYG의 기본 틀로 유지한다. 선택은 S1 → S3 → S5(a) 순서.** (agy 검토를 받아 S2 단독안을 S5(a)로 바꿈)

1. **S1 바로.** 렌더 보기 선택을 켜고, 포커스·우클릭 복사가 이 선택을 알게 고친다.
2. **S3.** 왼쪽 여백 블록 선택은 우리 코드만으로 되고, 복사가 원문 md라 메모 앱에 맞다.
3. **S5(a)가 근본 해결.** 뿌리는 하나다: Slint가 "포인터 아래 글자 위치"를 알려 주지 않는다. 이 함수 하나만 Slint에 PR로 넣으면(받아들여질 때까지 `[patch.crates-io]` git 고정), 나머지(여러 줄 선택 표시, 클릭/드래그 구분)는 공개 API로 된다. 이것으로 "선택 안 됨"과 "누른 자리에 커서가 안 감"이 함께 풀린다. 크기 영향은 거의 없다고 본다[추정, 빌드 후 확인]. 포크를 원치 않으면 S5(b)로 시작할 수 있지만 어긋남 위험이 있다.
4. 진짜 WYSIWYG(W2)는 S5까지 써 본 뒤에도 부족할 때 다시 판단한다.

## 6. 기현님이 정할 것

1. S5(a)를 위해 **Slint 포크(`[patch.crates-io]`, git 고정)**를 들여도 되나, 아니면 포크 없이 S5(b)로 갈까. 업스트림 PR은 기현님 GitHub 계정으로 올라간다(외부 공개).
2. S5 전까지는 렌더 보기(설정 "렌더")에서만 글자 선택이 된다. 그동안 라이브 보기는 지금처럼 둔다(제안).
3. 줄을 넘는 선택을 블록 단위(S3)로 충분하다고 볼지.

## 구현 (2026-12-01, 기현님 승인)

S5(a)로 S1·S3까지 한 번에 했다. S1(`selectable`)은 따로 켜지 않았다: 선택은 MdView가 직접 칠한다.
- Slint 포크: `vendor/slint/`(i-slint-common·core·compiler 1.19.1), 바뀐 곳은 "Glasslet patch"로 찾는다. `StyledText.byte-offset-at(x, y)`과 Rust `StyledText::raw_text()`. 워크스페이스 `Cargo.toml`의 `[patch.crates-io]`.
- MdView(`parts.slint`): 줄마다 누름을 받아 그 줄의 글자 위치로 시작하고, 끌면 포인터 아래 줄이 스스로 글자 위치를 찾아 알린다. 선택은 걸친 줄마다 `set-selection-offsets`로 칠하고, 글자 없는 줄(빈 줄·구분선·표)은 배경으로 보인다. 드래그 없는 클릭은 그 글자 자리에서 편집(라이브: 그 줄, auto: 원문 편집기).
- 왼쪽 여백 누름·끌기 = 줄 단위 선택. `Ctrl+A` 전부, `Ctrl+C`와 우클릭 복사 = 원문 md(목록·제목 기호 포함), `Esc` 풀기, `Shift+클릭` 넓히기. 글이 바뀌면 선택은 풀린다.
- 위치 변환은 `memo-core md::source_offset_of`, `source_line_span`(테스트 있음).
- 코드 블록 줄도 `StyledText`(고정폭)로 바뀌어 선택된다.
- 헤드리스 확인: 라이브·렌더·auto에서 여러 줄 드래그 선택과 복사, 누른 자리 편집(라이브·auto), 여백 선택, Ctrl+A.
- 알려진 점: 글자 선택이 굵게 등의 가운데서 끝나면 복사한 md에 여는 기호만 남는다(예: `**굵`). 렌더 보기에서 링크는 `Ctrl+클릭`으로 연다(그냥 클릭은 선택·편집).

## 교차 검토

Antigravity(`agy -p`)가 Slint 소스와 대조해 검토했다. 반영: 클릭/드래그 구분은 winit 이벤트로 가능, 여러 `StyledText`에 동시 선택 표시 가능, IME 근거 줄 번호 정정, S1의 포커스·우클릭 복사 보완, 순서를 S1 → S3 → S5로. 유지: `TextInput` 단일 서식, W1 유지 결론(agy도 동의).

## 시험 방법 (재현)

`parts.slint:229`의 `StyledText`에 `selectable: true;` 한 줄을 넣고 fast 빌드, 헤드리스 sway에서 `view: "render"`와 `"live"` 설정으로 각각 열어 `tools/vp/vp`로 드래그했다. 시험 변경은 되돌렸다.
