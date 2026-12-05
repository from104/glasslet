# Glasslet Suite 설정·기록 동기화 설계

2026-12-03. 기현님: "기왕 하는거 calc 등의 설정, 기록도 구글 드라이브 동기화 하자". Memo 드라이브 동기화(MEMO-SYNC-DESIGN)와 같은 드라이브 공간·같은 로그인으로, Suite 모든 앱의 **사용자 설정과 기록**을 PC끼리 맞춘다. 창 위치처럼 **그 PC에만 맞는 값은 동기화하지 않는다.**

다루지 않는 것: Memo 메모(MEMO-SYNC), Day 일정(캘린더 서비스 동기화), Todo 할 일(Todo 스레드가 따로).

## 1. 원칙
1. **잃지 않는다.** 동기화가 이 PC 파일을 바꾸기 전, 원래 파일을 `<state>/sync/backup/<날짜>/<앱>/<파일>`에 남긴다(30일). 드라이브에 올리기 전엔 직전 판을 다시 읽어 확인한다(MEMO-SYNC §4와 같음).
2. **판단은 해시와 base로만.** 파일 시각으로 "새것이 이김"은 없다. 문서마다 마지막 동기화 때 내용(base)을 상태에 두고 3방향으로 합친다.
3. **설정은 키마다, 기록은 항목마다 합친다.** 통째로 덮지 않는다. 둘 다 같은 키를 바꿨으면 이 PC 값(먼저 동기화한 PC 값을 받은 뒤 다음 PC가 올리므로 결국 한 값으로 모인다).
4. **기기 값은 아예 안 나간다.** 올릴 때 빼고, 받을 때 이 PC 값을 그대로 둔다.
5. **앱이 켜져 있어도 안전.** 각 앱의 쓰기 잠금 안에서 확인 후 쓴다. 앱은 파일이 밖에서 바뀌면 다시 읽는다(§6). 안 그러면 앱이 옛 값으로 덮고, 그게 다시 올라가 다른 PC 변경을 되돌린다.

## 2. 로그인은 Suite 하나
- 지금 Memo가 가진 로그인(키체인 `glasslet-memo`/`google`, `memo/sync.json`)을 Suite 것으로 옮긴다: 키체인 `glasslet`/`google-drive`, `<config>/sync.json` `{"google": true, "email", "memos": true, "settings": true}`. 옛 자리는 한 번 읽어 옮긴다(아직 배포 전이라 사실상 정리).
- 범위는 그대로 `drive.appdata` 하나. 한 번 로그인으로 메모·설정 둘 다. 각각 끌 수 있다.
- 공용 crate **`glasslet-drive`**(새): 계정(로그인·로그아웃·상태), `signed_in() -> Drive`, 동기화 잠금(`keep_fresh`), 공용 상태 폴더, 그리고 이 문서의 설정 엔진. Memo 동기화와 Todo 동기화도 로그인·잠금은 여기서 가져간다. → **Todo 스레드에 알릴 안정 API**(§9).

## 3. 드라이브 쪽 모양
같은 appDataFolder. 항목 하나 = 문서 하나. `appProperties.k = "cfg"`, `name = "cfg/<앱>/<파일>"` (예 `cfg/calc/settings.json`). 내용 = 기기 값을 뺀 문서(UTF-8). 문서는 지우지 않는다(묘비 없음): 이 PC에 파일이 없으면 받아 오고, 드라이브에 없으면 올린다.

## 4. 문서와 합치는 법

| 앱 | 파일 | 종류 | 기기 값(안 나감) |
|---|---|---|---|
| Suite | `<config>/shared.json` (주 시작, 24시간제, 날짜 모양) | 설정 | 없음 |
| Suite | 밝기 모드(`look`) 저장 자리 | 설정 | — (확인 후) |
| Calc | `calc/settings.json` | 설정 | 창 크기·위치(`width` `height` `x` `y`), `alwaysOnTop`, `historyOpen`, `currentNumber`, `formulaDraft`, `isShiftLocked` |
| Calc | `calc/history.csv` | 기록 | — |
| Calc | 메모리 레지스터(`memory`, settings 안) | 설정 키 | 동기화 **함** (사용자 데이터) |
| Clock | `clock/settings.json` | 설정 | `size` `pos` `onTop` `tab` `autostart` `ringHere` `noTrayTold` `updateCheck` |
| Clock | 알람 `reminders/clock.json` | 항목(id) | — |
| Clock | `presets.json`, `cities.json` | 목록 | — |
| Clock | `holidays.json` | 설정(통째, 내려받은 휴일 표라 큼) | — |
| Clock | `history.jsonl`(타이머·스톱워치 기록) | 기록 | — |
| Day | `day/settings.json` | 설정 | `onTop` `alpha`(창 투명도) `data_dir` `view`(지금 보는 보기, Todo의 view.json처럼) `hidden`(숨긴 캘린더: 캘린더가 PC마다 다름) |
| Day | `day/window.json` | **동기화 안 함**(전부 기기 값) | |
| Todo | `todo/settings.json` | 설정 | `data_dir` (Todo 스레드 지적: 이 PC의 경로) |
| Todo | `todo/window.json`, `todo/view.json` | **안 함**(창·펼침 상태) | |
| Memo | `memo/settings.json` | 설정 | `dataDir` `list` `listOpen` `listFolded` `boards` `memos` `autostart` |

- 화면 표시: 설정 동기화 상태는 조용히 보인다 — Memo·Todo·Day는 기존 동기화 표시에(문제일 때만: 로그인 풀림 → "구글에 다시 로그인", 그 밖의 실패 → "동기화 실패"), 설정 페이지에 "설정 동기화" 한 줄(Calc·Clock은 이 줄만). 꺼짐·오프라인·아직 안 함이면 아무것도 안 보이고 토스트는 없다.

(정확한 키 경로는 구현 때 각 `to_json`에서 확인해 표를 고친다. "기기 값" 목록은 JSON 포인터.)

### 4.1 설정(키마다 3방향)
- 객체는 안으로 들어가며 키마다: base와 비교해 한쪽만 바꿨으면 그쪽, 둘 다 바꿨으면 이 PC. 한쪽이 지운 키는 다른 쪽이 안 바꿨을 때만 지운다.
- 배열은 값 하나로 본다(통째 3방향).
- 기기 값 경로는 올리기 전에 빼고, 받은 문서에 이 PC 값을 다시 끼운다.
- 읽을 수 없는 JSON은 건드리지 않고 "건너뜀"으로 보고.

### 4.2 기록(항목마다, 합집합)
- 항목의 **정체성 = 내용 지문**(Calc 기록: 시각+식+결과, Clock 기록: 줄 전체). Calc의 `id`는 PC마다 1부터 세므로 PC끼리 겹친다 → 지문으로 맞추고, 합친 뒤 이 PC에서 id를 다시 매긴다(Calc의 기존 `merge_records`와 같은 방식).
- base에 있던 항목이 한쪽에서 사라졌으면 지운 것(다른 쪽도 지움). 메모(Calc 기록의 `memo`)처럼 항목 안 값이 바뀐 건 그 키만 3방향.
- 앱의 최대 개수 규칙(Calc 기록 상한 등)은 합친 뒤 시각 순으로 적용. 상한에 밀려 빠진 항목은 백업에 남는다.

### 4.3 항목(id마다)
- 알람·프리셋·도시처럼 id나 값 자체가 정체성인 목록: id마다 3방향(§4.1을 항목 객체에 적용). 한쪽만 지웠으면 지움, 지운 쪽 대 고친 쪽이면 고친 쪽이 남음.
- 알람의 "다음 울릴 때"(`at`)처럼 앱이 계산하는 값은 받은 뒤 앱이 다시 계산한다.

## 5. 한 번의 동기화
1. Suite 동기화 잠금(`<state>/sync/`, keep_fresh). 메모 동기화와 같은 잠금을 쓴다(동시에 둘이 같은 토큰을 갱신하지 않게). **이 잠금은 동기화 회차끼리만 막는다.** 앱의 저장·알림 동작·모바일 onPause는 절대 이 잠금을 잡지 않는다. 이 PC 파일을 쓰는 순간에만 그 앱의 짧은 쓰기 잠금(파일 하나 쓰는 동안, 대기 2초 이하)을 같이 잡고, 네트워크 요청은 그 잠금 밖에서 한다.
2. 드라이브 목록(끝까지, 실패면 중단) → `k=cfg` 항목.
3. 문서마다: 이 PC 파일(없으면 빈 문서), 드라이브 내용(없으면 없음), base(상태). 합친 결과가 이 PC와 다르면 **앱 잠금 안에서** 파일이 아직 읽은 그대로인지 확인하고 백업 후 쓴다. 드라이브와 다르면 직전 md5 재확인 후 올린다. base 저장.
4. 문서 하나가 실패해도 다른 문서는 계속. 네트워크 오류는 중단(한 것은 남음).

## 6. 앱이 켜져 있을 때
- 각 앱은 자기 설정 파일이 밖에서 바뀌면(시각·크기) 다시 읽고 화면에 반영한다. Calc는 이미 한다(CLI 때문에). Clock·Day·Todo·Memo 설정은 이번에 추가한다(2초마다 stat 하나).
- 저장도 Calc처럼: 디스크가 내가 마지막으로 읽은 것과 다르면 다시 읽어 내가 바꾼 키만 얹는다.
- 언제: 앱마다 켤 때, 설정·기록 저장 5초 뒤, 10분마다. 같은 잠금이라 앱 여럿이 동시에 돌려도 한 번에 하나.
  - 구현(`glasslet-settings-sync::auto`, 모든 앱 공용): 한 회차는 **모든 문서**를 맞춘다(드라이브 목록 한 번). 앱은 **자기 파일과 `shared.json`만** 지켜본다(mtime이 바뀌면 동기화되는 부분만 비교 — 창 위치만 바뀐 건 저장으로 치지 않음; 다른 프로그램·CLI가 쓴 것도 포함). 실패하면 1·2·4·8·16·30분, 잠금을 다른 회차가 쥐었으면 15초 뒤(실패 아님), 로그인이 멈췄으면 sync.json이 바뀔 때까지 쉼, 꺼져 있거나 로그인 안 했으면 조용히 건너뜀. 화면에는 아무것도 띄우지 않는다(마지막 오류는 `glasslet-cli sync status`). 끌 때는 돌고 있는 회차만 8초까지 기다린다(끌 때 새로 돌리지 않음). Memo의 "지금 동기화"는 설정 회차도 바로 부른다.

## 7. CLI
```
glasslet-cli sync                 # 메모 + 설정 지금 (--json)
glasslet-cli sync status          # 로그인, 마지막 동기화, 문서별 상태
glasslet-cli sync google [--client FILE] | off
glasslet-cli sync settings on|off # 설정·기록 동기화만 켜고 끄기
```
`memo sync …`는 그대로 둔다(메모만).

## 8. 화면
- 각 앱 설정 페이지에 "구글 드라이브 동기화" 한 줄: 로그인 상태와 마지막 동기화, 켜고 끄기(Suite 공용 값이라 한 앱에서 켜면 모두 켜짐). 머리 단추는 Memo만(나머지 앱은 조용히).
- 받은 설정이 화면에 바로 반영되면 애니메이션으로 바뀐다(틴트·밝기는 이미 부드럽게 바뀜).

## 9. Todo 스레드와 공유할 API (glasslet-drive)
- `account::{status, sign_in, sign_out, drive(now) -> Result<(Ureq, Drive), String>}`
- `lock(paths) -> DirLock`(keep_fresh), `Paths { config_root, state }`
- 드라이브 항목 이름 규칙: 앱마다 접두사(`cfg/`, Todo는 `todo/`), `appProperties.k`로 종류 구분. 남의 `k`는 건드리지 않는다(Memo 엔진·설정 엔진 모두 자기 `k`만 본다).

## 10. 열린 것
- Clock `holidays.json`(내려받은 표)을 동기화할지: 각 PC가 받아도 되므로 빼는 쪽을 추천.
- 알람이 모든 PC에서 울리는 문제: Clock의 `ringHere`(기기 값)가 이미 PC별로 정한다.

## 11. 검토 반영과 1차 범위 (2026-12-03)
Fable 하위 에이전트 호출이 자동 모드에서 막혀, 상위 검토(advisor)와 agy로 대신 검토했다. 반영:
- **첫 동기화는 드라이브가 이긴다.** base가 없으면 이 PC를 "안 바뀜"으로 보고 합친다. 그래서 새 PC의 기본값이 모두의 설정을 덮지 않는다. 드라이브에 문서가 없을 때만 이 PC 것이 올라간다. 상태를 잃어도 같다.
- **키가 없다고 지운 게 아니다.** 한쪽에 없는 키는 다른 쪽 값을 둔다(옛 버전 앱이 모르는 키). 설정에서는 키 삭제가 퍼지지 않는다.
- **비교는 동기화되는 부분만, 정규화해서.** 기기 값과 파생값을 뺀 뒤 키 정렬 JSON(기록은 id 0인 CSV)으로 비교한다. 창을 옮겨도 "바뀜"이 아니다. Calc가 시스템 언어를 따를 때 쓰는 `locale`은 뺀다.
- **불투명도는 모든 앱에서 기기 값.** 배경·화면에 따라 다르다. 틴트·밝기 모드는 동기화.
- **앱 목록에 들어가는 조건:** 밖의 변경을 다시 읽고, 저장할 때 디스크 값을 덮지 않는 앱만. 지금 조건을 갖춘 것은 Calc(설정·기록, `reload_external` + 저장 시 병합, `calc/` 잠금)와 Suite `shared.json`. Clock·Day·Todo·Memo 설정은 각 앱에 "다시 읽기"를 넣은 뒤 표에 추가한다(다음 단계).
- **Calc 기록 파일은 `calc/history.csv`**(앱·CLI 모두). 기록은 내용 지문으로 맞추고 이 PC의 id를 다시 매긴다. 상한(100)으로 밀린 항목은 다른 PC에서도 빠진다(양쪽 다 상한이 같다).
- **키체인은 UI 스레드에서 읽지 않는다.** 동기화 스레드만 읽는다.
- **실행:** `glasslet-cli sync`(모든 부분), Memo 앱의 동기화 루프(트레이에 늘 있는 앱)가 메모 다음에 설정도 돌린다. 둘째 PC의 설정 변경은 3분 안에 들어온다.
- 구현: crate `glasslet-settings-sync`(merge, history, DOCS 표, `SettingsPart`). 시험: 새 PC 합류(기본값이 안 이김, 창 위치 유지), 양쪽이 다른 키, 옛 앱이 모르는 키, 기록 합집합·삭제·PC별 id, 읽을 수 없는 파일.

## 12. 두 PC가 동시에 올릴 때 (Todo 스레드 지적, 2026-12-03)
드라이브에는 조건부 쓰기가 없어서, 두 PC가 거의 같은 순간에 같은 항목을 올리면 나중 것이 먼저 것을 덮는다. 먼저 올린 PC는 자기가 올린 내용을 base로 알고 있어서, 다음 회차에 "드라이브만 바뀜"으로 보고 자기 편집을 잃을 수 있었다.
- **해결:** 올릴 때마다 `appProperties.h`에 덮어쓴 판들의 MD5 앞 8자리를 최근 10개까지 남긴다. 이 PC의 base가 그 목록에 없으면 "내가 올린 판을 못 본 PC가 덮었다"로 본다.
- **Memo:** 그 경우 "드라이브만 바뀜"이 아니라 충돌로 처리한다. 두 내용이 다 남는다(충돌 사본).
- **설정:** 직전에 올리기 전의 base(`prev`)가 그 목록에 있으면 그것을 base로 3방향 병합한다. 그래서 두 PC가 바꾼 키가 다 남는다. 없으면 첫 동기화처럼 합친다.
- 시험: 두 경우 모두 동시 업로드를 흉내 내어 두 편집이 다 남는지 확인한다.

## 13. Clock 추가
Clock 설정(`clock/settings.json`)이 들어갔다. Clock이 밖의 변경을 다시 읽고(`absorb_settings`) `clock/` 잠금 안에서 저장한다. 기기 값은 `size` `pos` `onTop` `tab` `alpha` `autostart` `updateCheck` `ringHere` `noTrayTold`. 알람(`reminders/clock.json`, Suite가 같이 쓰는 파일)·프리셋·도시는 다음 단계.
