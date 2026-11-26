# QCalc → Glasslet 100% 이식 계획 (초안)

기준: QCalc 0.13.7 (`~/work/qcalc`, b156c624). 각 단계는 QCalc의 해당 `__tests__`를 Rust로 옮겨 통과시키면 끝난다.
(?) 는 아직 소스로 확인하지 못한 항목이다.

## 1. 기능 목록 (QCalc 쪽 근거 파일)

### 1.1 엔진 (`src/core/calculator/*`, `src/constants/CalcButtonSet.ts`)
| 묶음 | 기능 | Glasslet 0.1 |
|---|---|---|
| 기본 | 숫자·`.`·`±`·⌫·C, `+ − × ÷ =`, `%`, `x²`, `√x`, `1/x`, 연속 연산 | ✅ |
| Shift 레이어 | `xⁿ`(r) `ⁿ√x`(t) `10ⁿ`(f) `x%y`(g) `x!`(h) `sin cos tan`(Q W E, 도 단위) `int`(v) `frac`(b), `abs` | ❌ |
| 상수 | π(z) π/2(a) e(c) φ(x) ln2(d) ln10(s) | ❌ |
| 메모리 | MS MR MC M+ M− M× M÷ (Ctrl 조합) | ❌ |
| Shift | 한 번 누르기(`'`) / 잠금 | ❌ |
| 정밀도 | 64자리 BigNumber, 넘침 막기 | ✅ |
| 표시 | 묶음 쓰기 on/off, 묶음 단위 3/4, 소수 자릿수 −1(제한 없음)·0~n (`NumberUtils.ts`, 테스트 61) | 일부 |

### 1.2 모드 5개 (Ctrl+1~5, Ctrl+Tab·←/→ 로 전환)
- **표준** — 위 엔진.
- **단위** (`UnitBaseData.ts`, `UnitPanel.vue`) — 16분류: 길이 넓이 부피 무게 각도 온도 에너지 힘 시간 속도 압력 데이터 주파수 휘도 조도 전하. 원본·대상 단위, 바꾸기, 단위 표시 토글(Alt+\\). Shift 레이어는 빠른 연산 `×2 ×3 ×5 ÷2 ÷3 ÷5 ×10 ×100 ×1000 ÷10 ÷100 ÷1000`.
- **환율** (`CurrencyConverter.ts`, `CurrencyBaseData.ts`) — 340종(법정·암호·귀금속), API 키 없음. Frankfurter → fawazahmed0 → jsDelivr 순서로 받고, 못 받으면 내장 기준값. 기호 표시 토글. Shift 레이어 `+5 +10 +100 −5 −10 −100 ×10… ÷1000`.
- **진법** (`RadixConverter.ts`, `RadixPanel.vue`) — 2/8/10/16, 워드 크기 8/16/32/64, 접두·접미 표시(Alt+Ctrl+\\), A~F 입력, `x<<y x>>y AND OR XOR NOT NAND NOR XNOR`, 정수가 아니면 먼저 정수로 바꾸고 알림. Shift a1/b1/a2/b2 (?).
- **수식** (`FormulaMath.ts`, `formulaStore.ts`, `FormulaField.vue`) — mathjs `all` + BigNumber 64자리. 각도는 도. `@`=현재 값, `$`=메모리(비면 오류). 빈 수식에서 이항 연산자로 시작하면 `@` 자동 삽입. 인라인 편집기(빈 상태에서 Space·Enter), ↑/↓ 수식 기록, 기록에서 불러오기, 도움말(?)과 함수 목록, 오류 분류(`FormulaError.ts`).

### 1.3 기록 (`CalculatorRecord.ts`, `RecordCard.vue`, `useRecordManager.ts`)
검색(Ctrl+F), 메모, 삭제·되돌리기·전체 삭제 확인, 복사 변형(표시값·숫자만·수식·메모·시간), 기본/보조 패널·수식 칸으로 불러오기, CSV 내보내기·가져오기, 글자 크기(Ctrl+[ ]), 맨 위로.

### 1.4 설정 (`settingsStore.ts`, `SettingCard.vue`)
다크 모드(시스템·밝게·어둡게, Alt+D), 테마, 언어(시스템 따르기 포함), 항상 위(Alt+T), 시작 시 패널 초기화(Alt+I), 햅틱(Alt+P), 계산기별 숫자 형식(Alt+N), 묶음 쓰기·단위(Alt+,), 소수 자릿수, 버튼 추가 표시, 자동 업데이트, 기록 글자 크기, 설정 JSON 내보내기·가져오기·초기화.

### 1.5 테마 (`ThemesData.ts`, `ThemeEditor.vue`)
내장 9종: default azalea autumn forest ocean amethyst slate grey highcontrast. 편집기: 새로 만들기·이름·UI/패널/버튼 색·미리보기·삭제.

### 1.6 화면·대화상자
넓은 화면은 기록 패널이 옆에, 좁은 화면은 탭(`WideLayout`/`NarrowLayout`). 팁(ShowTips), 변경 내역, 정보, 도움말, 자동 업데이트, Snap 첫 실행, 마이그레이션 안내.

### 1.7 플랫폼
10개 언어(ko en ja zh hi de es fr pt ru), 결과 읽어 주기(Linux AT-SPI announcement, 그 밖은 aria-live), 창 크기·배경색 기억, 클립보드 붙여넣기, 패키지 환경 감지(snap·flatpak), 자동 업데이트(Windows·AppImage), Android(스와이프·햅틱).

## 2. 이식 단계

| 단계 | 내용 | 완료 기준 |
|---|---|---|
| **0.2 엔진** | Shift 레이어·상수·메모리 7종·Shift 잠금, 표시 형식(묶음·자릿수). 초월함수(sin cos tan, ln exp, 소수 거듭제곱, n제곱근)를 `glasslet-core`에 급수로 직접 구현(새 의존성 없음) | Calculator·Math·Memory·InputHandler·OperationHandler·State·NumberUtils 테스트 이식 통과 |
| **0.3 저장** | 설정·기록을 설정 폴더 JSON에 저장, 창 크기 기억, 복사·붙여넣기, 기록 패널(검색·메모·삭제·되돌리기·CSV) | Record·settingsStore 테스트 |
| **0.4 진법** | 진법 모드 전체 | RadixConverter 테스트 45 |
| **0.5 단위** | 16분류 데이터(코드 생성으로 옮김), 빠른 연산 레이어 | UnitConverter 테스트 |
| **0.6 수식** | 자체 파서(아래 범위), `@` `$`, 기록 이동, 도움말 | formulaStore·FormulaError 테스트 |
| **0.7 환율** | 3단계 조회 + 내장 기준값, 캐시 | 오프라인에서도 동작 |
| **0.8 테마·언어** | 테마 9종 → 유리 색조 + 색조 편집기, 다크 3단, 10개 언어(Slint `@tr` + 번들 번역) | i18n 짝 맞추기 테스트 |
| **0.9 플랫폼** | 결과 읽어 주기, 항상 위, 팁·정보·변경 내역, 자동 업데이트 | Orca 확인 |

수식 범위 제안: 도움말에 실린 것 = `+ − * / ^ %(나머지)`, 괄호, `sqrt nthRoot abs ceil floor round exp log log10 log2 factorial gcd lcm max min mod sin cos tan asin acos atan atan2`, 상수 `pi e phi`, `deg`. mathjs의 행렬·단위·복소수는 뺀다.

## 3. 결정 (기현님 '다 승인', 2026-11-26 — 추천안 채택)
- 단축키: QCalc 배치 그대로, 단 Shift 레이어는 `'` 다음 글자 하나(예: `'` `q` = sin), Ctrl/Alt 조합은 한 글자 대체키도 둔다. 색조 키는 `t`에서 옮긴다.
- 범위: 데스크톱 기능 먼저 전부, Android·햅틱·스와이프·자동 업데이트·Snap/마이그레이션 안내는 마지막 단계.
- 호환: QCalc 설정 JSON·기록 CSV를 읽는다.

### 원래 질문
1. 단축키: QCalc는 `Shift+Q`, Ctrl·Alt 조합을 쓴다. Glasslet 규칙은 한 글자. 또 Glasslet의 `t`(색조)가 QCalc의 `t`(ⁿ√x)와 겹친다.
2. "100%"에 Android·햅틱·스와이프, 자동 업데이트, Snap·마이그레이션 대화상자가 들어가는지.
3. QCalc의 설정 JSON·기록 CSV를 Glasslet이 그대로 읽어야 하는지.
4. ~~테마~~ → 결정(기현님, 2026-11-26): **테마·버튼 모양·반투명 창은 Glasslet 것, 배치·글꼴·화면 구성(좁은 창·넓은 창, 기록·설정·도움말·정보)은 QCalc를 따른다** (같은 날 두 번째 지시로 고침). QCalc 테마 9종은 유리 색조(tint)로만 옮기고, 편집기도 유리판 색조 편집으로 만든다. 레이아웃·패널도 QCalc 모양을 따라 하지 않고 기능만 옮긴다.

## 4. 재 보고 정할 것
- 환율 HTTP+TLS(ureq+rustls 예상)가 바이너리에 더하는 크기.
- 10개 언어 글꼴 크기, 소프트웨어 렌더러에서 힌디(데바나가리) 글자 모양이 맞는지.
- Slint에서 결과 읽어 주기(AccessKit announcement 또는 ATK 대체).
