# Glasslet Clock

[English](README.md)

트레이에 사는 유리 아날로그 시계예요. [Glasslet Suite](../../README-ko.md)의 앱이고, Suite 0.3.0에 첫 버전으로 들어 있어요.

## 기능

- **시계.** 디지털 줄, 음력 날짜, 다른 시간대 시계가 함께 있는 아날로그 시계판.
- **개수 제한 없는 알람.** 요일, n일·n주마다, 매월(`15`, `last`, `3rd tue`), 매년, 음력 날짜(1900~2050, 윤달 포함), 공휴일 건너뛰기. 지운 알람은 되돌리기가 되는 휴지통으로 가요.
- **타이머와 스톱워치**를 여러 개 동시에, 랩 기록도.
- **울림.** 울림 창과 시스템 알림, 다시 알림. 컴퓨터가 꺼져 있거나 잠든 동안 놓친 알람은 돌아왔을 때 보여 줘요.
- **Memo 알림.** Glasslet Memo에서 *알림 설정*을 고른 메모는 여기서 울리고, 그 메모를 열어 줘요.
- **스크립트.** [`glasslet-cli clock`](../glasslet-cli/README-ko.md#clock)으로 같은 알람, 타이머, 스톱워치를 읽고 바꿔요.
- 틴트 여섯 가지, 라이트·다크, 한국어와 영어. `F1`을 누르면 키가 나와요.

창을 닫아도 Clock은 트레이에 남아 알람이 울려요. Clock은 하나만 돌고, 다시 실행하면 창을 보여 줘요.

## 아직 확인하지 못한 것

헤드리스 Linux 데스크톱(네이티브 Wayland)에서 확인했어요. 아직: X11(트레이, 항상 위, 다시 열 때 자리, 울림 창이 포커스를 뺏지 않는지), 실제 소리와 알림, 자동 시작, 트레이 없는 GNOME, Windows.

## 빌드

```sh
cargo run --profile fast -p glasslet-clock
cargo build --release -p glasslet-clock    # target/release/glasslet-clock
```

로직은 `glasslet-clock-core`에, 달력(음력, 공휴일, 반복 규칙)은 `glasslet-cal-core`에 있어요. 둘 다 UI가 없고 단위 테스트가 있어요. 설계는 [CLOCK-DESIGN.md](../../docs/CLOCK-DESIGN.md)이고, 그 15절에 이 버전에서 달라진 점이 있어요.
