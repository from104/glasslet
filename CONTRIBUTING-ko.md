# Glasslet에 기여하기

[English](CONTRIBUTING.md)

도와주셔서 고마워요. 빌드, 테스트, 코드 구조는 [DEVELOP-ko.md](DEVELOP-ko.md)부터 보세요.

## 번역 가이드

Glasslet은 한국어와 영어로 되어 있어요. 일본어, 중국어, 힌디어, 독일어, 스페인어, 프랑스어, 포르투갈어, 러시아어는 단위·통화 이름은 이미 있고, 화면 문구가 아직 없어서 영어로 나와요.

### 번역 파일 위치

| 파일 | 내용 |
|---|---|
| `crates/glasslet-calc-core/src/i18n/strings.tsv` | 모든 화면 문구: 첫 열의 영어 문구가 키이고, 그 뒤로 언어마다 한 열(`en ko ja zh hi de es fr pt ru`) |
| `crates/glasslet-calc-core/src/i18n/names.tsv` | 단위 분류, 단위, 통화 이름, id별(`cat.length` …) |
| `crates/glasslet-calc/docs/help-<언어>.md` | 도움말 화면 |
| `crates/glasslet-calc/docs/tips-<언어>.md` | 짧은 팁, `%%` 줄로 하나씩 나눔 |

두 표는 탭으로 나눈 글이에요. 탭을 지켜 주세요. `{}`는 값 자리라서 영어에 있는 만큼 번역에도 있어야 해요. `\n`은 토스트 안의 줄바꿈이에요.

### 기존 번역 고치기
1. `strings.tsv` 첫 열에서 영어 문구를 찾아요.
2. 그 줄의 내 언어 칸을 고쳐요.
3. `cargo test`를 돌려요. `tables_are_complete`가 모든 줄에 한국어가 있는지, `{}` 개수가 맞는지 봐요.

### 새 언어 더하기
1. `strings.tsv`의 그 언어 열을 채워요(`names.tsv`도 확인).
2. `help-<언어>.md`와 `tips-<언어>.md`를 만들고, `crates/glasslet-calc/src/main.rs`의 `HELP`와 `TIPS`에 등록해요.
3. `main.rs`의 `OFFERED`에 언어 코드를 더해서 설정 → 언어 목록에 나오게 해요.
4. 빌드해서 모든 화면을 둘러봐요. 언어에 따라 자리가 더 필요할 수 있어요.

## 접근성

Glasslet은 화면 낭독기, 손가락 하나, 막대, 스위치로 쓰여요. 그대로 지켜 주세요:

- 누를 수 있는 모든 요소에 `accessible-role`과 `accessible-label`을 달고, 눌리는 것에는 `accessible-action-default`도 달아요. 키는 글자 모양이 아니라 기능을 읽어요(`keys.rs`의 `spoken`).
- 저절로 바뀌는 결과는 라이브 리전이에요: 계산 결과와 토스트에 `accessible-live-region`을 써요.
- 모든 기능은 키보드로 되어야 하고, 조합키보다 한 키가 좋아요. 있는 단축키를 깨지 말고, `tests/shift_layer.rs`에 테스트를 더해요.
- 대화상자는 열릴 때 키보드 포커스를 가져가고 닫힐 때 돌려줘요. `Esc`로 닫혀요.
- 움직임은 설정 → 화면 전환을 따라요. 애니메이션은 창의 `fade`/`motion` 값을 써서, 끄면 멈춰요.
- 모든 색조에서 대비를 확인해요. 고대비도요.

## 버그 신고와 기능 요청

프로젝트 이슈 트래커에 이렇게 적어 주세요:
- 한 일을 차례대로, 누른 키까지,
- 기대한 것과 실제로 일어난 것,
- 시스템(OS, 데스크톱, Wayland/X11)과 Glasslet 버전이나 커밋.

QCalc와 다르게 동작하면 그것도 알려 주세요. 버그가 아니라면 QCalc 동작이 기준이에요.
