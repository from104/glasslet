# 단축키 정리

다섯 앱(Calc, Memo, Day, Todo, Clock)의 키보드 단축키 현황, 충돌, 통일안.
기준: devel `ca1120a` (0.4.4). 코드 변경 없음. 통일안은 결정 전 제안이다.

## 출처

| 앱 | 원본 | 도움말 표 |
|---|---|---|
| Calc | `crates/glasslet-calc/src/main.rs` `key_id`, `glasslet-calc-core/src/keys.rs` (키패드), `ui/app.slint` | `APP_KEYS` (테스트 없음) |
| Memo | `ui/memo.slint`, `ui/list.slint`, `ui/board.slint`, `ui/parts.slint` (줄 편집) | `main.rs` 도움말 문자열 (테스트 없음) |
| Day | `ui/app.slint` `key-pressed`, `src/main.rs` `key` | `HELP_KEYS`, `help_keys_are_wired` 테스트가 코드와 대조 |
| Todo | `ui/app.slint` `key-pressed`, `src/main.rs` `key` | `pages.rs` `KEYS` (도움말과 같은 표) |
| Clock | `ui/app.slint` `key-pressed`, `src/menus.rs` `key` | `menus.rs` `help_text` (테스트 없음) |
| 공통 | `glasslet-ui/ui/shell.slint` (메뉴, 확인 창), `date.slint` (날짜 선택기), `tips.slint` | — |

Android: 다섯 앱 모두 데스크톱과 같은 Slint 핸들러를 쓴다. 차이는 Back 키(Esc와 같은 순서로 닫고, 닫을 것이 없으면 앱을 나감)와 F11 없음(터치에서 꺼짐) 두 가지다. 외장 키보드의 나머지 키는 데스크톱과 같다. Clock 알람이 울릴 때 Back은 다시 알림이다.

표기: `—` 없음. 굵은 글씨는 다른 앱과 어긋나는 칸.

## 1. 공통 동작 비교

| 동작 | Calc | Memo | Day | Todo | Clock |
|---|---|---|---|---|---|
| 도움말 | F1 | F1 | F1 · `?` | F1 · `?` · Ctrl+/ | F1 |
| 정보(About) | **F2** | — | — | — | — |
| 설정 | **`o` · F3** | **—** | Ctrl+, · **`S`** | Ctrl+, | Ctrl+, |
| 밝게/어둡게 | Alt+D | Alt+D | Alt+D | Alt+D | Alt+D |
| 팁 | **F5** | **F5** (목록) | — | — | **F5** |
| 지금 동기화 | — | — | **F5** · `R` | **F5** | — |
| 전체 화면 | — | — | F11 | F11 | — |
| 닫기·뒤로 | Esc | Esc | Esc | Esc | Esc |
| 앱 종료 | **`q`** | — | — | — | — |
| 검색 | Ctrl+F | Ctrl+F · `/` (목록) | `/` · **Ctrl+F 없음** | `/` · **Ctrl+F 없음** | Ctrl+F · `/` |
| 새로 만들기 | — | **Ctrl+N** | **`C` · `Q`** | **`N`** | **`N` · `+`** |
| 열기 | — | Enter (목록) | Enter | **Enter = 제목 편집** | Enter |
| 자세히·편집 | — | — | `E` · Ctrl+E | `E` | `E` |
| 이름 바꾸기 | — | F2 (보드) | F2 (캘린더) | F2 (제목) | — |
| 지우기 | — | Delete (목록) · **Ctrl+D** (메모) | Delete · Backspace | Delete | Delete |
| 되돌리기 | Ctrl+Z | Ctrl+Z | Ctrl+Z · `Z` · `U` | Ctrl+Z · `U` | Ctrl+Z |
| 다시 실행 | — | — | Ctrl+Y | Ctrl+Y | — |
| 모두 고르기 | — | Ctrl+A (목록) | — | Ctrl+A | Ctrl+A (알람) |
| 여러 개 고르기 | — | Ctrl/Shift+클릭 | — | Shift+↑↓ · Ctrl/Shift+클릭 | Ctrl/Shift+클릭 |
| 항목 메뉴 | Menu · Shift+F10 | Menu · Shift+F10 (목록·보드) | Menu · Shift+F10 · **`O`** | Menu · Shift+F10 · **`O`** · `.` | Menu · Shift+F10 |
| 복사 | Ctrl+C (결과) | Ctrl+C (본문) | Ctrl+C (일정) | — | Ctrl+C (랩, 도움말에 없음) |
| 붙여넣기 | Ctrl+V (숫자) | Ctrl+V (본문) | Ctrl+V (일정) | — | — |
| 보기·탭 전환 | Ctrl+1…5 · ← → | — | `1`…`5` · `D W M X A` | `1`…`6` | `1`…`4` · ← → |
| 목록 이동 | — | ↑↓ Home End PgUp PgDn | 화살표 · PgUp PgDn = 기간 | ↑↓ Home End PgUp PgDn | ↑↓ Home End |
| 켜기·끄기, 완료 | — | — | Space (할 일 완료) | Space (완료) | Space (알람 켜기·타이머 시작) |
| 이동 모드 | — | — | `V` | `V` | — |
| 별표 | — | — | — | `S` · `+` `=` · `-` | — |
| 잠긴 메모 즉시 가리기 | — | F12 | — | — | — |

공통 하위 부품(모든 앱 같음):
- 메뉴: ↑↓ 고르기, Enter 실행, Esc 닫기.
- 확인 창: Enter 확정, ← → Tab 선택 전환, `Y` 예, `N` 아니오, Esc 취소.
- 날짜 선택기: 화살표 이동, PgUp/PgDn 달 이동, `T` 오늘, `W` 다음 주, `M` 다음 달, `0` 지움, Enter·Space 고르기.
- 팁 창: ← → 넘기기, Esc 또는 그 앱의 팁 키(F5) 닫기.

## 2. 같은 키, 다른 동작

맨글자(수식 키 없음):

| 키 | Calc | Day | Todo | Clock |
|---|---|---|---|---|
| `S` | 키패드 | 설정 | 별표 | 다시 알림 (울릴 때) |
| `O` | 설정 | 항목 메뉴 | 항목 메뉴 | — |
| `N` | — | 다음 기간 | 빠른 추가 | 추가 |
| `Q` | 종료 | 빠른 추가 줄 | — | — |
| `P` | 색조(tint) | 이전 기간 | — | — |
| `R` | 키패드 | 동기화 | — | 초기화 (타이머·스톱워치) |
| `L` | 키패드 | 음력 표시 | 목록 패널 (좁은 창) | 랩 |
| `B` | 키패드 (16진수) | 캘린더 목록 | 알림 | — |
| `D` | 키패드 (16진수) | 일 보기 | 마감일 | — |
| `M` | — | 월 보기 | 다른 목록으로 옮김 | — |
| `H` | 키패드 | 공휴일 표시 | 완료 그룹 접기 | — |
| `A` | 키패드 (16진수) | 목록 보기 | 하위 작업 추가 | — |
| `G` | 키패드 | 날짜로 가기 | 목록으로 가기 | — |
| `F` | 키패드 (16진수) | — | — | 시계 모양 (시계 탭) |
| `E` | 키패드 (16진수) | 일정 시트 | 자세히 | 편집 |
| `Y` | 기록 | — | — | — |
| `Space` | 수식 입력 (수식 모드) | 할 일 완료 | 완료 | 켜기·시작·정지 |
| `+` | 키패드 | 캘린더 추가 | 별표 켜기 | 추가 |
| `-` `=` | 키패드 | 시간 칸 낮게·높게 | 별표 끄기·켜기 | — |
| `[` `]` | 소수 자릿수 | 일정 30분 짧게·길게 | 들여쓰기 해제·들여쓰기 | — |
| `,` `.` | `,` 자릿수 묶음 | 이전·다음 기간 | `.` 항목 메뉴 | — |

수식 키:

| 키 | 앱별 동작 |
|---|---|
| F2 | Calc 정보 · Memo 보드 이름 · Day 캘린더 이름 · Todo 제목 편집 |
| F3 | Calc 설정 · 나머지 없음 |
| F4 | Calc 기록 · 나머지 없음 |
| F5 | Calc·Memo·Clock 팁 · Day·Todo 동기화 |
| Ctrl+E | Memo 원문↔렌더 · Day 일정 시트 |
| Ctrl+D | Memo 메모 삭제 (Alt+D는 다섯 앱 모두 밝게/어둡게) |
| Ctrl+L | Memo 체크박스 |
| Ctrl+[ ] | Calc 기록 글자 크기 · Todo 들여쓰기 |
| Ctrl+1…5 | Calc 모드 · Memo 제목 1~3 (줄 편집 중) |
| Ctrl+Esc | Todo 들여쓰기 해제 (도움말에 없음) |

## 3. 같은 동작, 다른 키 (요약)

1. **F5**: 팁 3앱, 동기화 2앱. 가장 큰 충돌.
2. **설정**: Ctrl+, 3앱. Calc는 `o`·F3, Memo는 키 없음, Day는 `S`도 씀.
3. **새로 만들기**: Ctrl+N, `N`, `+`, `C`, `Q`. Day의 `N`은 다음 기간.
4. **검색**: Day·Todo에 Ctrl+F 없음. Calc는 `/`가 나눗셈이라 Ctrl+F만.
5. **다시 실행**: Day·Todo만 Ctrl+Y.
6. **도움말 `?`**: Day·Todo만.
7. **동기화**: 다섯 앱 모두 Drive 동기화가 있으나 키는 Day·Todo만.
8. **Enter**: Todo만 제목 편집, 나머지는 열기.
9. **`O`**: Day·Todo 메뉴, Calc 설정.
10. **삭제**: Memo 메모 창만 Ctrl+D. 나머지는 Delete.

## 4. 도움말과 코드의 차이

| 앱 | 코드에만 있는 키 |
|---|---|
| Calc | `q` 종료, Alt+T 고정, Alt+I, Alt+N, Alt+C/Alt+V (보조 복사·붙여넣기), `;`, Menu 키 |
| Memo 목록 | Ctrl+N, F1, F5 팁, Menu 키 (목록 표에 없음) |
| Memo 메모 | Ctrl+A·Ctrl+C (렌더 보기에서 줄 고르기·복사) |
| Day | F2 캘린더 이름 바꾸기 |
| Todo | Ctrl+Esc 들여쓰기 해제, PgUp/PgDn |
| Clock | F5 팁, Ctrl+C 랩 복사, Menu 키, Home/End |

## 5. 통일안 (제안)

원칙
- 한 글자 우선, 수식 키는 많아야 하나. 3키 조합은 두지 않는다 (Todo Ctrl+Shift+↑↓, Ctrl+Alt+Enter는 대체 키가 있으므로 유지).
- 다섯 앱 공통 계층은 같은 키·같은 뜻으로 맞춘다. 앱 고유 글자는 앱 안의 관례(Day = Google 캘린더, Todo = Google Tasks, Calc = QCalc 키패드)를 따른다.
- 공통 계층 키는 앱 고유 글자로 덮지 않는다.
- 키를 없애지 않는다. 옮기는 경우에도 옛 키는 한 릴리스 동안 남기고 도움말에서만 뺀다.

공통 계층

| 동작 | 통일 키 | 바뀌는 앱 |
|---|---|---|
| 도움말 | F1 · `?` (Calc는 `?` 제외, 키패드 충돌 확인 후) | Memo 목록·Clock에 `?` 추가 |
| 설정 | Ctrl+, | Calc·Memo에 추가 (Calc `o`·F3, Day `S`는 유지) |
| 밝게/어둡게 | Alt+D | 없음 |
| 지금 동기화 | F5 | Calc·Memo·Clock: F5를 동기화로 |
| 팁 | F6 | 다섯 앱: 팁을 F6으로 (Calc·Memo·Clock은 F5에서 옮김) |
| 전체 화면 | F11 | 없음 (Calc·Memo·Clock은 작은 창이라 두지 않음) |
| 검색 | Ctrl+F · `/` (Calc는 Ctrl+F만) | Day·Todo에 Ctrl+F 추가 |
| 새로 만들기 | Ctrl+N + 앱 글자 | Day(빠른 카드)·Todo(빠른 추가)·Clock(추가)에 Ctrl+N 추가 |
| 되돌리기·다시 | Ctrl+Z · Ctrl+Y | Calc·Memo 목록·Clock에 Ctrl+Y (되돌린 것이 있는 곳만) |
| 이름 바꾸기 | F2 | Calc: 정보를 F2에서 다른 키로 (결정 2) |
| 지우기 | Delete | Memo 메모 창: Delete는 글자 지우기이므로 Ctrl+D 유지, 도움말에 사유 표기 |
| 모두 고르기 | Ctrl+A | Day는 고를 수 있는 여러 항목이 없어 제외 |
| 항목 메뉴 | Menu · Shift+F10 | Memo 메모 창에 추가 |
| 닫기 | Esc (Android Back) | 없음 |
| 앱 종료 | 없음 (창 닫기 버튼) | Calc `q`는 결정 3 |

앱 고유 글자: 그대로 둔다. 2절의 `S` `N` `L` `B` `D` 등 충돌은 앱 안에서는 일관되고, 각 앱이 따르는 원본 앱(Google 캘린더, Google Tasks, QCalc)과 같다. 바꾸면 그 원본에 익숙한 사람의 손이 틀린다.

예외로 맞출 것 하나: Day의 설정 `S`. Todo·Clock에서 `S`는 별표·다시 알림이라 같은 글자가 앱마다 "켜는" 동작이다. Day는 Ctrl+,가 이미 있으므로 `S`는 남기되 도움말 첫 줄에서 Ctrl+,를 앞세운다.

변경 개수(안 그대로 갈 때): 키 추가 18건, 키 이동 4건(F5 팁 3앱, Calc F2), 삭제 0건, 도움말 표 수정 5앱.

## 6. 결정 필요 항목

1. **F5 = 동기화, 팁 = F6** (추천). 다른 안: F5 = 팁 유지, 동기화는 `R`(Day 방식)로 통일. 이 안은 Todo·Clock의 `R` 충돌(Clock 초기화)을 만든다.
2. **Calc F2 정보**: QCalc의 F1~F5 배열. 추천은 정보를 F1 도움말 페이지 안 링크로 옮기고 F2는 비워 둠(Calc에는 이름 바꿀 대상이 없음). 다른 안: QCalc 배열 그대로 유지하고 예외로 표기.
3. **Calc `q` 종료**: 다른 앱에는 키보드 종료가 없다. 추천은 유지(QCalc 관례, 다른 앱 글자와 겹치지 않음). 다른 안: 다섯 앱 공통으로 Ctrl+Q 추가.
4. **Todo Enter = 제목 편집**: Google Tasks 관례. 추천은 유지.
5. 통일 후 공통 계층을 `glasslet-ui`나 `glasslet-shell`의 표 하나로 모으고, Day처럼 도움말 표를 코드와 대조하는 테스트를 다섯 앱 모두에 둘지.
