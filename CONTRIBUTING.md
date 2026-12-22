# Glasslet에 기여하기

[English](CONTRIBUTING-en.md)

빌드, 테스트, 코드 구조는 [DEVELOP.md](DEVELOP.md)에 있다.

## 번역 가이드

Glasslet은 한국어와 영어로 되어 있다. 일본어, 중국어, 힌디어, 독일어, 스페인어, 프랑스어, 포르투갈어, 러시아어는 단위·통화 이름은 이미 있고, 화면 문구가 아직 없어 영어로 나온다.

### 번역 파일 위치

| 파일 | 내용 |
|---|---|
| `crates/glasslet-calc-core/src/i18n/strings.tsv` | 모든 화면 문구: 첫 열의 영어 문구가 키이고, 그 뒤로 언어마다 한 열(`en ko ja zh hi de es fr pt ru`) |
| `crates/glasslet-calc-core/src/i18n/names.tsv` | 단위 분류, 단위, 통화 이름, id별(`cat.length` …) |
| `crates/glasslet-calc/docs/help-<언어>.md` | 도움말 화면 |
| `crates/glasslet-calc/docs/tips-<언어>.md` | 짧은 팁, `%%` 줄로 하나씩 나눔 |

두 표는 탭으로 나눈 글이다. 탭을 지킨다. `{}`는 값 자리라서 영어에 있는 만큼 번역에도 있어야 한다. `\n`은 토스트 안의 줄바꿈이다.

### 기존 번역 고치기
1. `strings.tsv` 첫 열에서 영어 문구를 찾는다.
2. 그 줄의 내 언어 칸을 고친다.
3. `cargo test` 실행. `tables_are_complete`가 모든 줄의 한국어와 `{}` 개수를 확인한다.

### 새 언어 더하기
1. `strings.tsv`의 그 언어 열을 채운다(`names.tsv`도 확인).
2. `help-<언어>.md`와 `tips-<언어>.md`를 만들고, `crates/glasslet-calc/src/docs.rs`의 `HELP`와 `TIPS`에 등록한다.
3. `main.rs`의 `OFFERED`에 언어 코드를 더해서 설정 → 언어 목록에 나오게 한다.
4. 빌드해 모든 화면을 확인한다. 언어에 따라 자리가 더 필요할 수 있다.

## 접근성

Glasslet은 장애가 있는 사람이 화면 낭독기, 스위치 등으로 쓴다. 다음을 지킨다:

- 누를 수 있는 모든 요소에 `accessible-role`과 `accessible-label`을 달고, 눌리는 것에는 `accessible-action-default`도 단다. 키는 글자 모양이 아니라 기능을 읽는다(`keys.rs`의 `spoken`).
- 저절로 바뀌는 결과는 라이브 리전이다. 계산 결과와 토스트에 `accessible-live-region`을 쓴다.
- 모든 기능은 키보드로 되어야 하고, 조합키보다 한 키를 쓴다. 있는 단축키를 깨지 않고 테스트를 더한다(Calc의 키보드 글자는 `crates/glasslet-calc-core/src/keys.rs`).
- 대화상자는 열릴 때 키보드 포커스를 가져가고 닫힐 때 돌려준다. `Esc`로 닫힌다.
- 움직임은 설정 → 화면 전환을 따른다. 애니메이션은 창의 `fade`/`motion` 값을 써서 끄면 멈춘다.
- 모든 색조에서 대비를 확인한다. 고대비 포함.

## 버그 신고와 기능 요청

프로젝트 이슈 트래커에 다음을 적는다:
- 한 일을 차례대로, 누른 키까지,
- 기대한 것과 실제로 일어난 것,
- 시스템(OS, 데스크톱, Wayland/X11)과 Glasslet 버전이나 커밋.

QCalc와 다르게 동작하면 그것도 적는다. 버그가 아니면 QCalc 동작이 기준이다.
