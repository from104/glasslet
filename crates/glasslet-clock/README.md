# Glasslet Clock

[English](README-en.md)

트레이에 상주하는 유리 시계(바늘·플립 시계판). [Glasslet Suite](../../README.md)의 앱. Suite 0.3.0에 첫 버전으로 포함.

## 기능

- **시계.** 디지털 줄, 음력 날짜, 다른 시간대 시계가 함께 있는 시계판. 시계판은 바늘과 플립 시계(디지털) 두 가지. 바늘 시계판 아래 디지털 줄도 작은 플립 시계. 설정의 *시계판*, 시계판 메뉴, 시계 탭의 `F`, `glasslet-cli clock face`로 바꾼다. 플립 시계는 시각이 바뀔 때 접히며 동작 줄이기를 켜면 곧바로 바뀐다.
- **Android 홈 화면 위젯.** 시각, 날짜, 다음 알람(이름 포함). 누르면 Clock이 열린다. 유리 모양, 밝게·어둡게, 크기 조절 가능.
- **개수 제한 없는 알람.** 요일, n일·n주마다, 매월(`15`, `last`, `3rd tue`), 매년, 음력 날짜(1900~2050, 윤달 포함), 공휴일 건너뛰기. 삭제한 알람은 휴지통으로 이동하며 되돌릴 수 있음.
- **타이머와 스톱워치**를 여러 개 동시에 사용 가능. 랩 기록 지원.
- **울림.** 울림 창, 시스템 알림, 다시 알림. 컴퓨터가 꺼져 있거나 잠든 동안 놓친 알람은 복귀 시 표시.
- **Memo 알림.** Glasslet Memo에서 *알림 설정*을 선택한 메모는 여기서 울리고 해당 메모를 연다.
- **스크립트.** [`glasslet-cli clock`](../glasslet-cli/README.md#clock)으로 같은 알람, 타이머, 스톱워치를 조회하고 변경.
- 틴트 여섯 가지, 라이트·다크, 한국어와 영어. `F1`: 키 목록.

창을 닫아도 Clock은 트레이에 남아 알람이 울린다. Clock은 하나만 실행되며 다시 실행하면 창을 표시한다.

## 아직 확인하지 못한 것

헤드리스 Linux 데스크톱(네이티브 Wayland)에서 확인. 미확인: X11(트레이, 항상 위, 다시 열 때 자리, 울림 창이 포커스를 뺏지 않는지), 실제 소리와 알림, 자동 시작, 트레이 없는 GNOME, Windows. 위젯의 다음 알람 표시와 휴대폰에서 알람이 실제로 울리는지도 확인하지 못했다.

## 빌드

```sh
cargo run --profile fast -p glasslet-clock
cargo build --release -p glasslet-clock    # target/release/glasslet-clock
```

로직은 `glasslet-clock-core`에, 달력(음력, 공휴일, 반복 규칙)은 `glasslet-cal-core`에 있다. 둘 다 UI 없음, 단위 테스트 있음. 설계: [CLOCK-DESIGN.md](../../docs/CLOCK-DESIGN.md). 이 버전에서 달라진 점은 15절.
