# 단축키 정리

다섯 앱(Calc, Memo, Day, Todo, Clock)의 키보드 단축키 현황, 충돌, 통일안.
조사 기준: devel `ca1120a` (0.4.4). 1절 표는 통일안 적용 후(2026-12-19) 키다. 2~4절은 적용 전 조사 기록이다. 결정과 적용 내용은 5절.

## 출처

| 앱 | 원본 | 도움말 표 |
|---|---|---|
| Calc | `crates/glasslet-calc/src/keymap.rs` `key_id`, `glasslet-calc-core/src/keys.rs` (키패드), `ui/app.slint` | `APP_KEYS` (테스트 없음) |
| Memo | `ui/memo.slint`, `ui/list.slint`, `ui/board.slint`, `ui/parts.slint` (줄 편집) | `main.rs` 도움말 문자열 (테스트 없음) |
| Day | `ui/app.slint` `key-pressed`, `src/main.rs` `key` | `HELP_KEYS`, `help_keys_are_wired` 테스트가 코드와 대조 |
| Todo | `ui/app.slint` `key-pressed`, `src/main.rs` `key` | `pages.rs` `KEYS` (도움말과 같은 표) |
| Clock | `ui/app.slint` `key-pressed`, `src/menus.rs` `key` | `menus.rs` `help_text` (테스트 없음) |
| 공통 | `glasslet-ui/ui/shell.slint` (메뉴, 확인 창), `date.slint` (날짜 선택기), `tips.slint` | — |

Android: 다섯 앱 모두 데스크톱과 같은 Slint 핸들러를 쓴다. 차이는 Back 키(Esc와 같은 순서로 닫고, 닫을 것이 없으면 앱을 나감)와 F11 없음(터치에서 꺼짐) 두 가지다. 외장 키보드의 나머지 키는 데스크톱과 같다. Clock 알람이 울릴 때 Back은 다시 알림이다.

표기: `—` 없음.

## 1. 공통 동작 비교

| 동작 | Calc | Memo | Day | Todo | Clock |
|---|---|---|---|---|---|
| 도움말 | F1 | F1 · `?` (목록·보드) | F1 · `?` | F1 · `?` · Ctrl+/ | F1 · `?` |
| 정보(About) | 메뉴 | 메뉴 | 메뉴 | 메뉴 | 메뉴 |
| 설정 | Ctrl+, · `o` · F3 | Ctrl+, | Ctrl+, · `S` | Ctrl+, | Ctrl+, |
| 밝게/어둡게 | Alt+D | Alt+D | Alt+D | Alt+D | Alt+D |
| 팁 | F6 | F6 (목록) | F6 | F6 | F6 |
| 지금 동기화 | F5 (설정 동기화) | F5 | F5 · `R` | F5 | F5 (설정 동기화) |
| 전체 화면 | — | — | F11 | F11 | — |
| 닫기·뒤로 | Esc | Esc | Esc | Esc | Esc |
| 앱 종료 | — | — | — | — | — |
| 검색 | Ctrl+F | Ctrl+F · `/` (목록) | Ctrl+F · `/` | Ctrl+F · `/` | Ctrl+F · `/` |
| 새로 만들기 | — | Ctrl+N | Ctrl+N · `C` · `Q` | Ctrl+N · `N` | Ctrl+N · `N` · `+` |
| 열기 | — | Enter (목록) | Enter | Enter = 제목 편집 (Google Tasks 관례) | Enter |
| 자세히·편집 | — | — | `E` · Ctrl+E | `E` | `E` |
| 이름 바꾸기 | — | F2 (보드) | F2 (캘린더) | F2 (제목) | — |
| 지우기 | — | Delete (목록) · Ctrl+D (메모 창: Delete는 글자 지우기) | Delete · Backspace | Delete | Delete |
| 되돌리기 | Ctrl+Z | Ctrl+Z | Ctrl+Z · `Z` · `U` | Ctrl+Z · `U` | Ctrl+Z |
| 다시 실행 | — | — | Ctrl+Y | Ctrl+Y | — |
| 모두 고르기 | — | Ctrl+A (목록) | — | Ctrl+A | Ctrl+A (알람) |
| 여러 개 고르기 | — | Ctrl/Shift+클릭 | — | Shift+↑↓ · Ctrl/Shift+클릭 | Ctrl/Shift+클릭 |
| 항목 메뉴 | Menu · Shift+F10 | Menu · Shift+F10 | Menu · Shift+F10 · `O` | Menu · Shift+F10 · `O` · `.` | Menu · Shift+F10 |
| 복사 | Ctrl+C (결과) | Ctrl+C (본문) | Ctrl+C (일정) | — | Ctrl+C (랩) |
| 붙여넣기 | Ctrl+V (숫자) | Ctrl+V (본문) | Ctrl+V (일정) | — | — |
| 보기·탭 전환 | Ctrl+1…5 · ← → | — | `1`…`5` · `D W M X A` | `1`…`6` | `1`…`4` · ← → |
| 목록 이동 | — | ↑↓ Home End PgUp PgDn | 화살표 · PgUp PgDn = 기간 | ↑↓ Home End PgUp PgDn | ↑↓ Home End |
| 하위 할 일로 · 최상위로 | — | — | — | Tab · Shift+Tab · `]` `[` · Ctrl+] Ctrl+[ | — |
| 켜기·끄기, 완료 | — | — | Space (할 일 완료) | Space (완료) | Space (알람 켜기·타이머 시작) |
| 이동 모드 | — | — | `V` | `V` | — |
| 별표 | — | — | — | `S` · `+` `=` · `-` | — |
| 잠긴 메모 즉시 가리기 | — | F12 | — | — | — |

공통 하위 부품(모든 앱 같음):
- 메뉴: ↑↓ 고르기, Enter 실행, Esc 닫기.
- 확인 창: Enter 확정, ← → Tab 선택 전환, `Y` 예, `N` 아니오, Esc 취소.
- 날짜 선택기: 화살표 이동, PgUp/PgDn 달 이동, `T` 오늘, `W` 다음 주, `M` 다음 달, `0` 지움, Enter·Space 고르기.
- 팁 창: ← → 넘기기, Esc 또는 F6 닫기.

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

## 5. 결정과 적용 (2026-12-19)

기현님 결정:
1. F5 = 지금 동기화, 팁 = F6: 적용.
2. Calc F2(정보) 제거: 적용. 정보는 ≡ 메뉴에서 연다. F2는 Calc에서 비어 있다.
3. Calc `q` 끝내기 제거: 적용. 맨 `q`는 아무 일도 하지 않는다(키패드의 `Q`는 sin 그대로).
4. Todo Enter = 제목 편집: 유지.

원칙
- 다섯 앱 공통 동작은 같은 키·같은 뜻. 앱 고유 글자는 앱의 원본 관례(Day = Google 캘린더, Todo = Google Tasks, Calc = QCalc 키패드)를 따르고 바꾸지 않는다.
- 3키 조합은 새로 두지 않는다.

적용한 공통 계층

| 동작 | 키 | 바꾼 앱 |
|---|---|---|
| 도움말 | F1 · `?` | Memo 목록·보드, Clock에 `?` 추가. Calc는 `?`가 키패드(함수 목록)라 F1만 |
| 설정 | Ctrl+, | Calc, Memo(목록·메모·보드)에 추가 |
| 지금 동기화 | F5 | Calc·Clock: 설정 동기화(꺼져 있으면 아무 일 없음). Memo: 메모 동기화(꺼져 있으면 설정 화면, 로그인이 풀렸으면 다시 로그인) |
| 팁 | F6 | 다섯 앱. 팁 창도 F6으로 닫힘 |
| 검색 | Ctrl+F · `/` | Day·Todo에 Ctrl+F 추가 |
| 새로 만들기 | Ctrl+N | Day(빠른 카드, `C`와 같음)·Todo(빠른 추가, `N`과 같음)·Clock(추가)에 추가 |
| 항목 메뉴 | Menu · Shift+F10 | Memo 메모 창에 추가(오른쪽 클릭 메뉴) |

제안했으나 넣지 않은 것
- Calc·Memo·Clock의 Ctrl+Y: 이 앱들의 되돌리기는 "지운 것 되살리기" 하나뿐이고 다시 실행할 기록이 없다. 다시 실행 기능을 만들 때 함께 넣는다.
- Memo 메모 창·보드의 F6: 팁 창이 목록 창에만 있다.

## 6. Day·Todo 대조 (2026-12-22)

| 항목 | 전 | 후 |
|---|---|---|
| 설정 | 두 앱 모두 Ctrl+,로 열리나 ≡ 메뉴 표시는 Day `S`, Todo Ctrl+, | 메뉴 표시는 다섯 앱 모두 Ctrl+, |
| 동기화·도움말 표시 (Day ≡ 메뉴) | `R` · `?` | F5 · F1 |
| 하위 할 일 (Todo) | `]` `[` · Ctrl+] Ctrl+[. Tab은 포커스 이동, 제목 입력 중에는 무시됨 | Tab · Shift+Tab 추가. 목록에서도, 제목 입력 중에도 동작 |

의도한 차이
- `S`: Day는 설정(Google 캘린더), Todo는 별표(Google Tasks). Day의 `S`와 `R`은 보조 키로 남고 도움말에 적는다.
- Day에는 하위 할 일이 없어 Tab은 포커스 이동이다.

Todo의 Tab 규칙
- 고른 할 일이 있고 목록에 포커스가 있으면 들여쓰기다. 옮길 수 없는 자리(맨 위 줄, 이미 하위인 줄)에서도 포커스는 움직이지 않는다.
- Esc로 고르기를 풀면 Tab은 다시 버튼 사이를 옮겨 다닌다. 버튼에 포커스가 있을 때도 그렇다.

남은 일
- 공통 계층을 `glasslet-ui`/`glasslet-shell`의 표 하나로 모으고, Day처럼 도움말 표를 코드와 대조하는 테스트를 Calc·Memo·Clock에도 둘지는 미정.
