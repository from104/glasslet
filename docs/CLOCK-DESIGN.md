# Glasslet Clock 설계 (초안 3, 구현 전)

기준 문서: [SUITE-PLAN.md](SUITE-PLAN.md). 형식·원칙은 [MEMO-DESIGN.md](MEMO-DESIGN.md)와 같다. 검토: [CLOCK-DESIGN-REVIEW.md](CLOCK-DESIGN-REVIEW.md)(2026-11-29) 반영, 반영 내역은 13절.

## 1. 원칙 (기현님 2026-11-29)
1. **미려함**: Glasslet 테마(GlassWindow, 틴트, 불투명도, Calc의 글래스 버튼·글꼴·여백) 그대로. 화면마다 주인공 하나만 크게.
2. **심플·직관**: 기능은 적게, 설명 없이 쓸 수 있게. 설정은 꼭 필요한 것만.
3. **연동**: Clock이 스위트의 **알림 담당**. Memo·Day·Todo의 알림을 Clock이 울리고, 울림에서 바로 그 앱의 항목으로 간다.
- 영어·한국어. 애니메이션은 부드럽지만 빠르게(120~180ms, ease-out, 튐 없음).
- 시작 < 200ms. 상주(창 없음) 시 CPU 거의 0, 메모리 < 30MB. 창을 연 상태의 메모리는 실측 후 목표를 정함(OpenGL 드라이버 몫이 커서).

## 2. 프로세스 모델 (기현님 2026-11-29 확정: 트레이 상주)
- `glasslet-clock` 한 프로세스가 **트레이 상주**, 자동 시작 기본 켬(Linux autostart `--background`, Windows 시작프로그램).
- **`--background`로 뜨면 Slint 창을 만들지 않는다**(트레이 + 알림 엔진만). 창은 처음 열 때 만든다. 창을 닫았을 때 `hide()`로 메모리가 목표를 넘으면 창을 없애고 다시 열 때 새로 만든다(실측 후 결정).
- **단일 인스턴스와 명령 전달 = 로컬 소켓**(`interprocess` crate: Linux Unix 소켓 / Windows 이름 있는 파이프). 잠금 파일은 신호를 보낼 수 없고, 현재 `glasslet-shell`의 Windows `process_alive()`는 항상 `true`인 임시 코드라 생존 판정에 쓸 수 없다.
  - 소켓 하나로: 이미 실행 중인지 판정, 두 번째 실행 → `show`, `--timer 25m --label …` 전달, 다른 앱·CLI의 "Clock 켜져 있나" 확인. 프로세스가 죽으면 OS가 소켓을 회수하므로 오판이 없다.
  - 명령은 한 줄 JSON(`{"v":1,"cmd":"show"}`), 같은 사용자만 접근(Linux 소켓 파일 0600, Windows 파이프 기본 ACL).
  - 이 IPC는 `glasslet-shell`에 두고 Memo의 "이미 실행 중 → 목록 창 앞으로"도 같이 해결.
- **트레이가 없는 환경**(순정 GNOME은 AppIndicator 확장 없이는 트레이가 안 보임): 시작 시 D-Bus `org.kde.StatusNotifierWatcher`와 `IsStatusNotifierHostRegistered`를 확인.
  - 트레이 없음 → 창을 닫으면 숨기지 않고 **최소화**, `--background`여도 최소화 상태로 창을 둠, ≡ 메뉴에 **"종료"** 노출, 처음 한 번 "트레이 확장이 없어 창을 최소화해 둡니다" 토스트.
  - 어떤 경우든 앱을 다시 실행하면 IPC로 창이 앞으로 온다(유령 프로세스 방지 안전망).
- 종료는 트레이 "종료" 또는 ≡ "종료". 켜진 알람이 있으면 확인 한 번.
- OS 예약 백업은 2차(10절).

## 3. 화면: 탭 3개
창 하나, 위에 작은 탭 3개: **시계 · 알람 · 타이머**. 탭 전환은 140ms 옆으로 미끄러짐 + 페이드. 기본 크기 약 340×440, 좁히면 시각만 남음.

### 시계
- 화면 가운데 큰 글래스 숫자 시각(초는 설정), 아래 날짜·요일.
- 숫자가 바뀔 때 위로 살짝 굴러감(160ms).
- 그 아래 **오늘 한 줄**(연동, 5절): "다음: 14:00 회의 · 할일 마감 2개 · 알람 07:30". 누르면 해당 앱이 열림. 다른 앱이 없으면 줄 자체가 없음.
- 세계 시계: 도시 최대 3개를 작은 줄로(도시 · 시각 · 시차). + 로 추가, 검색은 영·한·초성.
- 도시 데이터: 주요 도시 약 200개의 `영문명 · 한글명 · 국가 · IANA ID` 표를 바이너리에 내장(Calc `names.tsv`와 같은 방식). 표에 없으면 IANA ID 직접 입력.

### 알람
- 목록 한 줄 = 큰 시각 · 라벨 · 반복("평일") · 켜기 스위치. 맨 위 "다음 알람: 내일 07:30 (16시간 후)".
- 추가: + → 아래에서 시트(160ms). **Calc 키패드로 숫자만 치면 됨**(0730 → 07:30), 요일 칩(월~일, 아무것도 안 고르면 1회), 라벨. 끝.
- 소리·다시 알림은 알람마다 고르지 않고 설정 하나로(기본: 내장 소리, 점점 커짐, 5분 다시 알림).
- 목록 아래 **"다른 앱 알림"** 묶음(연동): Day 일정·Todo 마감·Memo 알림이 출처 아이콘과 함께 읽기 전용으로 보임. 누르면 그 앱에서 열림, 여기선 끄기만 가능.
- 삭제: 확인 없이 휴지통 + "되돌리기" 토스트, Ctrl+Z.

### 타이머 (스톱워치 겸용)
- 가운데 큰 **글래스 링**과 시간. Calc 키패드로 시간 입력, 프리셋 칩 4개(1·5·10·25분). 바꾸기: 길게 누르기 또는 칩에 포커스 후 `E`.
- 시간을 비워 두고 시작하면 **스톱워치**(0부터 올라감, 랩 버튼이 나타남). 따로 탭을 두지 않음.
- 동작 중: 링이 연속으로 줄어듦(창이 보일 때만 그림), 버튼은 일시정지 · +1분 · 재설정 셋.
- 타이머는 한 번에 하나. 라벨은 연동으로 들어올 때만 붙음(예: Todo "보고서 쓰기"에서 시작).
- 링 구현: Slint `Path` 호는 진행률 1.0에서 시작점=끝점이 되어 사라지므로 0.99999로 제한하거나 반원 두 개로 나눠 그림.

### 울림 창
- 화면 가운데 GlassWindow(따뜻한 amber 틴트 고정), 항상 위, 크기 고정. 시각 · 제목 · 큰 버튼 둘 **다시 알림** / **끄기**. 연동 알림이면 **열기**(Day 일정, Todo 항목, Memo 창), Todo면 **완료**도.
- **포커스를 빼앗지 않는다**: Windows는 `HWND_TOPMOST` + `SWP_NOACTIVATE`, Linux는 포커스 요청 없이 항상 위로만. 다른 앱에서 치던 Enter가 알람을 꺼 버리는 사고를 막는다.
- 사용자가 창을 눌러 포커스를 준 뒤에만 키가 먹고, 그래도 **표시 후 700ms 동안은 키 입력 무시**. 키: Enter = 끄기, S·Esc = 다시 알림.
- **동시에 여러 개**: 울림 창은 하나, 가장 이른 것을 크게 보여주고 아래 "외 2건" → 펼치면 줄마다 끄기·다시 알림, 맨 아래 "모두 끄기".
- 배경이 은은하게 숨쉬듯 밝아짐(2초 주기), 소리는 점점 커짐. 모션 줄임 설정이면 정지.
- 시스템 알림도 함께. Linux는 freedesktop 알림에 끄기·다시 알림 버튼. Windows 1차는 **버튼 없는 정보용 토스트**(누르면 울림 창으로), 버튼은 COM 활성화가 필요해 나중에. 집중 지원(방해 금지) 중에는 토스트가 숨겨질 수 있으므로 울림 창과 소리가 주 수단.
- 화면 잠금 중이면 알림 + 소리만, 풀리면 울림 창. 잠금 감지: Linux logind `LockedHint` + `org.freedesktop.ScreenSaver.GetActive` 함께 확인, Windows `WTSRegisterSessionNotification`.
- 10분 응답 없으면 자동 정지, 목록에 "응답 없음" 표시.

### 키보드 (마우스 없이 전부)
`1` `2` `3` 또는 `←` `→` 탭, `+` 추가, `Space` 시작/정지, `L` 랩, `R` 재설정, `E` 프리셋 바꾸기, `Delete` 삭제, `Ctrl+Z` 되돌리기, `Ctrl+,` 설정. 입력칸에 포커스가 있을 때는 한 글자 단축키를 끔.

### 설정 (이것만)
언어 · 테마 · 12/24시간 · 초 표시 · 알람 소리(내장 3종 중) · 볼륨 · 다시 알림 간격 · 자동 시작 · "이 PC에서 알람 울림"(동기화된 두 PC가 같이 울리지 않게).

### 빼는 것
아날로그 시계, 타이머 여러 개, 포모도로, 알람별 소리·볼륨, 사용자 소리 파일, 울림 기록 화면, 공휴일 건너뛰기, 바탕화면 위젯. 필요하면 나중에 하나씩 검토.

## 4. 시간 처리 (보이지 않는 정확성)
- 시간 crate는 **`jiff`**: Linux는 시스템 `/usr/share/zoneinfo`를 읽어 바이너리가 작고 OS 갱신을 따라감, Windows는 내장 tzdb + 시스템 시간대 → IANA 자동 매핑.
- 알람 = 벽시계 시각 + 요일 + 시간대 ID. 다음 시각은 매번 계산.
- 대기: `min(다음 알림까지 남은 시간, 30초)` 만큼 자고 깨면 벽시계를 다시 읽음 → ±1초.
- 시각 점프를 바로 알아채기:
  - Linux: `timerfd`(`CLOCK_REALTIME` + `TFD_TIMER_CANCEL_ON_SET`)로 NTP·수동 변경 즉시 감지, logind `PrepareForSleep(false)`로 절전 복귀.
  - Windows: `PowerRegisterSuspendResumeNotification(DEVICE_NOTIFY_CALLBACK)`(창 없이도, Modern Standby 포함), `PBT_APMRESUMEAUTOMATIC`도 처리. 시각·시간대 변경은 `WM_TIMECHANGE`.
- 시스템 시간대가 바뀌면(Windows `WM_TIMECHANGE`, Linux `/etc/localtime` 감시) `jiff::tz::db().reset()` 후 `TimeZone::system()`을 다시 읽음.
- 놓친 알람: 10분 이내면 바로 울림("7분 늦음"), 그보다 늦으면 "놓친 알람" 알림만. 이미 울렸던 것은 acks로 걸러 **재시작해도 다시 울리지 않음**(5절).
- 서머타임: jiff `Disambiguation::Compatible`(RFC 5545, Day의 .ics와 같은 규칙). 없는 시각은 앞으로 밀림(02:30 → 03:30), 두 번 있는 시각은 첫 번째만. 테스트로 고정. (한국은 서머타임 없음.)
- 타이머: 끝나는 벽시계 시각을 저장 → 재시작해도 이어짐.
- 스톱워치: 동작 중엔 단조 시계로 잼(벽시계 변경 영향 없음). 저장은 `{"acc_ms":…, "run_since":…}`(누적 + 현재 구간 시작), 일시정지면 `run_since`가 없음.

## 5. 연동: 알림 허브
### 원칙
- 각 앱은 **자기 항목의 주인**이다. Clock은 남의 데이터를 고치지 않고, 울리고 결과만 알린다.
- 데이터 약속은 **파일**(실행 순서·켜짐 여부와 무관), 즉시 신호는 2절의 **로컬 소켓**(Clock이 켜져 있을 때만, 없어도 동작함).
- **모든 파일은 쓰는 쪽이 하나**.

### 알림 폴더
```
<data>/glasslet/reminders/        # Linux ~/.local/share, Windows %APPDATA%
  day.json  todo.json  memo.json  # 각 주인 앱만 씀
  clock.json                       # Clock 자신의 알람(같은 형식 + 반복 규칙)
  acks/<기기 id>.json              # 그 PC의 Clock만 씀
```
- 항목: `{"v":1,"id":"01J…","at":"2026-12-01T13:50:00+09:00","title":"회의","note":"14:00 3층","open":{"app":"day","id":"01J…"},"actions":["done"]}`.
  - `at`은 울릴 시각(시간대 포함). 반복은 주인 앱이 다음 회차를 계산해 다시 씀(Clock 알람만 반복 규칙을 직접 가짐).
  - `actions`: `done`이 있으면 울림 창에 "완료" 버튼.
- **acks**(울린 결과): `{"v":1,"items":{"day:01J…@2026-12-01T13:50:00+09:00":{"state":"done|dismissed|snoozed|missed","at":"…","until":"…"}}}`. 키에 원래 `at`을 넣어 같은 일정의 다른 회차·시간 변경과 구분.
  - 주인 앱은 acks를 **읽기만** 하고, 자기 파일에서 끝난 항목을 지우거나 다음 회차로 바꿈(Todo는 `done`이면 완료 처리).
  - **Clock이 acks를 청소**: 원본 파일에서 항목이 사라졌거나 `at`이 바뀌면 그 ack를 지움, 그 외에도 30일 지난 것은 지움.
  - 다시 알림도 같은 키로 판정 → 다시 알림 대기 중에 원본이 취소·변경되면 다시 알림도 자동 취소.
  - 기기별 파일이라 동기화 폴더에서도 충돌 사본이 생기지 않음. "이 PC에서 알람 울림"이 꺼진 PC는 acks를 쓰지 않음. 주인 앱은 `acks/` 안의 모든 파일을 읽음.
- 감시: 파일 하나가 아니라 **`reminders/` 폴더 전체**를 `notify` + `notify-debouncer-full`(약 100ms)로 감시. 원자적 저장(임시 파일 → rename)에서도 놓치지 않음.
- **"열기" 보안**: 명령 문자열을 저장하지 않고 `{"app","id"}`만 저장. Clock이 허용 목록(`day`→`glasslet-day`, `todo`→`glasslet-todo`, `memo`→`glasslet-memo`)으로 실행파일을 고르고 `--open -- <id>` 형식으로만 실행. id는 길이 제한, 제어 문자·절대 경로·`..` 거부(Memo id는 데이터 루트 기준 상대 경로라서). 실행파일은 `current_exe()`와 같은 폴더를 먼저 찾고 없으면 PATH. 앱이 이미 켜져 있으면 그 앱의 소켓으로 보냄.
- 형식·검증·acks 처리는 `glasslet-shell`의 `reminders` 모듈 하나로 모든 앱이 공유. 버전 필드는 테스트로 고정.

### 앱별 연결
- **Day**: 일정마다 "알림 10분 전" 같은 선택 → `day.json`. Clock 시계 탭 "오늘 한 줄"에 다음 일정. 울림에서 "열기" → 그 일정.
- **Todo**: 마감 있는 할일 → `todo.json`(기본: 마감 당일 오전 9시, Todo 설정). 울림에서 "완료". 할일에서 "타이머 시작" → 소켓으로 `{"cmd":"timer","dur":"25m","label":"보고서 쓰기"}`(Clock이 꺼져 있으면 `glasslet-clock --timer …`로 실행).
- **Memo**: 메모 창 `…` 메뉴 "알림 설정" → 키패드 시트(공용 부품) → `memo.json`. 울림에서 "열기" → 그 메모 창이 앞으로.
- **Calc**: 연동 없음.
- 다른 앱이 아직 없으면 해당 파일이 없을 뿐, Clock은 그대로 동작. Clock이 꺼져 있으면(소켓 연결 실패) 다른 앱은 알림 설정 옆에 "Clock이 꺼져 있어 알림이 울리지 않습니다"를 작게 표시.
- 이 구조 때문에 **Clock을 Day·Todo보다 먼저** 만드는 것을 제안(Day·Todo는 알림을 파일에 쓰기만 하면 됨).

## 6. 데이터와 경로
```
설정 (기계마다)  ~/.config/glasslet/clock/settings.json         Windows %APPDATA%\glasslet\clock\
데이터 (동기화 가능) <data>/glasslet/reminders/                    (5절)
런타임 (이 PC만) ~/.local/state/glasslet/clock/state.json, lock  Windows %LOCALAPPDATA%\glasslet\clock\
```
- `state.json`: 타이머 끝 시각, 스톱워치 `acc_ms`/`run_since`·랩, 기기 id. 동기화 폴더에 섞이지 않게 런타임 폴더에 둠.
- 휴지통: `<data>/glasslet/reminders/.trash/`.
- `glasslet-shell::paths`에 `data_root()`(환경 변수 `GLASSLET_DATA_DIR`)와 `state_root()`(`GLASSLET_STATE_DIR`) 추가. 테스트는 세 변수를 모두 임시 폴더로 지정. 지금은 `GLASSLET_CONFIG_DIR`만 있음.
- 잘못된 JSON은 덮지 않고 `*.bad-날짜`로 보존 후 토스트(정보 유실 방지).

## 7. 소리
- 내장 3종은 **코드로 합성**(벨·차임·비프) 또는 아주 짧은 WAV. MP3·FLAC 디코더를 넣지 않음.
- `rodio`는 `default-features = false, features = ["playback"]`(+필요하면 WAV만). 바이너리 2~5MB 절약.
- **울릴 때만 출력 장치를 열고 끝나면 바로 닫음**: 상주 중 오디오 서버를 깨우지 않고, 블루투스 이어폰 연결·해제 후에도 그때의 기본 장치로 나감.
- 장치가 없거나 실패하면 시스템 알림 소리로 대체, 울림 창은 그대로.
- Linux 빌드에 `libasound2-dev` 필요 → DEVELOP 문서와 CI에 추가.

## 8. 디자인 메모
- 색: 창 틴트는 사용자 틴트, 울림 창만 amber 고정으로 한눈에 구분.
- 숫자: Calc 표시창과 같은 글꼴·굵기, 시계 탭에서는 크게(창 너비의 약 60%). Calc 숫자 글꼴 `Digital-7 Mono`는 개인용 프리웨어라 **스위트 배포 전 오픈 라이선스 숫자 글꼴 검토**(Calc와 같이 결정).
- 링·스위치·칩·키패드 버튼은 Calc 글래스 버튼과 같은 반투명·하이라이트·눌림 효과.
- 빈 상태: 알람이 없으면 가운데 흐린 "+ 알람 추가" 하나만.
- 키패드 시트는 `glasslet-ui`의 공용 부품(`TimeKeypad`)으로 → Memo·Day·Todo의 시간 입력도 같은 손맛.
- 애니메이션: 숫자 굴러감 160ms, 탭 140ms, 시트 160ms, 토스트 120ms. 연속 애니메이션은 링과 울림 숨쉬기뿐, 창이 보일 때만.
- 울림 창은 크기 고정(현재 `live_resize`가 창 하나만 다루므로 다중 창 확장 불필요).

## 9. CLI · crate · 의존성
### CLI
`glasslet-cli clock …` (core 사용).
- `clock now [--tz Asia/Tokyo]`
- `clock alarm add 07:30 [--days mon-fri] [--label 출근]`, `alarm ls [--json]`, `alarm on|off|rm|restore ID`, `alarm next`
- `clock timer 25m [--label …]`, `clock timer stop` (소켓으로 전달, Clock이 꺼져 있으면 오류 종료 1)
- `clock remind "약 먹기" --at 21:00` (clock.json에 1회 알림)
- 알람 추가 시 Clock이 꺼져 있으면 stderr로 "울리지 않습니다" 경고(종료 코드 0).

### crate
- `glasslet-clock-core`: 알람 규칙·다음 시각, 놓침 판정, 타이머·스톱워치 상태, 저장 형식. 현재 시각은 `Clock` trait로 주입(테스트에서 가짜 시계).
- `glasslet-shell`에 추가: `reminders`(형식·acks·열기 검증), `ipc`(로컬 소켓, 단일 인스턴스), 트레이 호스트 감지, 시스템 알림, 절전·잠금·시각 변경 이벤트, `paths::data_root/state_root`.
- `glasslet-ui`에 추가: `TimeKeypad`, 글래스 링.
- `glasslet-clock`: Slint UI, 울림 창, 소리.

### 의존성 (검토 반영)
| 역할 | 선택 | 비고 |
|---|---|---|
| 시간 | `jiff` | 4절 |
| 트레이 | Slint 내장 `SystemTrayIcon`(1순위) / `tray-icon`(`default-features=false`, `ksni`) | 검토서는 Slint 1.17+ 내장이라고 함. 현재 Cargo.lock에는 트레이 관련 crate가 없어 착수 전 시험으로 확인. GTK appindicator 계열은 쓰지 않음 |
| D-Bus | `zbus` | 이미 Cargo.lock에 있음(5.19). logind·트레이 감지·알림이 공유 |
| 알림 | Linux `notify-rust`(zbus) / Windows WinRT 토스트 | Windows는 AUMID 등록 필수(설치기 시작 메뉴 바로가기 + 첫 실행 시 `HKCU\Software\Classes\AppUserModelId\…`), 안 하면 토스트가 조용히 사라짐 |
| IPC | `interprocess`(local_socket) | 2절 |
| 파일 감시 | `notify` + `notify-debouncer-full` | 5절 |
| 소리 | `rodio`(playback만) | 7절 |
| Windows API | `windows` crate | 절전·잠금·포커스 없는 항상 위 |

## 10. 단계
- **1차 (clock-v0.1)**: 트레이 상주(+트레이 없음 대응)·자동 시작·로컬 소켓, 시계(+세계 3개), 알람(요일·1회·다시 알림), 타이머/스톱워치, 울림 창(포커스 비탈취·동시 울림) + 시스템 알림, 놓친 알람, reminders 읽기·acks, `glasslet-cli clock`.
- **2차**: OS 예약 백업을 둘로 나눔.
  - **앱이 꺼졌을 때 대신 울림**(PC는 켜져 있음): systemd 사용자 타이머 / 작업 스케줄러가 `glasslet-clock --ring ID`를 실행. 가능.
  - **절전에서 깨워 울림**: Linux는 사용자 타이머의 `WakeSystem=`이 `CAP_WAKE_ALARM` 권한이 없어 안 됨(시스템 타이머·root 필요), Windows `WakeToRun`은 전원 설정과 Modern Standby 기기에 따라 불안정. → **Windows만 "되면 좋음" 수준으로 시도, Linux는 하지 않음.** 사용자에게 "절전 중에는 울리지 않을 수 있음"을 설정 화면에 표시.
  - Memo "알림 설정"은 memo 2차와 같이.
- Day·Todo는 각자 1차에서 reminders 쓰기를 포함.

## 11. 패키징 (기현님 2026-11-29 확정)
- 실행파일은 앱마다 따로, **패키지는 `glasslet-suite` 하나**로 모든 앱을 묶음(deb·Flatpak·Snap·winget·zip 공통).
- 그래서 Flatpak·Snap에서도 앱들이 한 샌드박스 안에 있어 공용 `reminders/` 폴더, 다른 앱 실행, 로컬 소켓이 그대로 됨. 자동 시작만 Flatpak은 Background 포털(`ashpd`)로 등록.
- 시작 메뉴·데스크톱 항목은 앱마다 따로(Glasslet Calc, Glasslet Clock …), 앱 ID도 SUITE-PLAN 그대로.

## 12. 테스트
- core: 다음 시각(요일·1회·월말·서머타임 두 경우), 벽시계 점프·절전 8시간 후 놓침 판정, 타이머 재시작 복원, 스톱워치 일시정지·벽시계 점프 무관.
- reminders: 형식 왕복(버전 고정), 열기 검증(허용 안 된 앱·`-`로 시작·`..`·절대 경로 거부), acks 키·청소·재시작 중복 울림 없음·다시 알림 중 원본 취소, 기기별 acks 병합, 잘못된 JSON 보존, rename 저장 감지.
- ipc: 두 번째 실행 → show, 죽은 프로세스 뒤 즉시 재시작 가능(Windows 포함).
- UI: 헤드리스 sway 스크린샷(탭 3개, 울림 창·동시 울림, 링 0%·100%). 울림 창 700ms 키 무시.
- Windows CI: core·CLI·ipc. 실기기: 토스트(AUMID), Modern Standby 복귀, 포커스 비탈취.
- 메모리 실측: `--background`(창 없음), 창 열기 → 닫기 후 RSS를 Linux(Mesa)·Windows에서 기록.

## 13. 검토 반영 내역 (2026-11-29)
- 반영: 로컬 소켓 IPC, acks 단일 쓰기·청소·원래 시각 키, 트레이 없음 대응, Windows 토스트(AUMID·버튼은 나중), 울림 창 포커스 비탈취 + 700ms 가드, 동시 울림, `jiff` 확정과 시간대 변경 재읽기, 대기 시간 `min(남은 시간, 30초)`, timerfd·Windows 절전 API, `rodio` 축소·출력 장치 필요할 때만, 창 늦게 만들기·메모리 실측, 2차 OS 예약 기대치 조정, 폴더 감시 + 디바운스, 열기 보안(명령 대신 app+id), `data_root`/`state_root`, 기기별 acks, 도시 표, 스톱워치 저장 구조, 링 호 제한, 키보드 경로, 잠금 감지 이중 확인, 숫자 글꼴 라이선스.
- 확인 필요로 남김: Slint 내장 트레이(현재 의존성에 없음, 시험 구현으로 확인).
- 바꾼 결정: 서머타임 없는 시각은 "다음 유효 시각"에서 RFC 5545 `Compatible`(한 시간 뒤로 밀림)로. Day의 .ics와 같은 규칙이 낫다고 판단.

## 14. 열린 결정
1. ~~알람 상주 방식~~ → 트레이 상주, OS 예약 백업은 2차(기현님 2026-11-29).
2. 개발 순서: Clock을 Day·Todo보다 먼저(제안, 알림 허브라서) / 원래 순서(memo → todo → clock → day).
3. 타이머 + 스톱워치를 한 탭으로 합침(제안) / 따로 탭.
4. 놓친 알람 허용: 10분(제안) / 30분 / 항상 울림.
5. ~~Flatpak·Snap~~ → 모든 형식에서 `glasslet-suite` 패키지 하나, 실행파일은 앱별(기현님 2026-11-29).
