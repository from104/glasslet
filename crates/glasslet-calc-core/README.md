# glasslet-calc-core

The engine of [Glasslet Calc](../glasslet-calc/README.md) and `glasslet-cli calc`. It has no UI dependency and holds every rule; the app only shows its state and sends key ids. QCalc 0.13.7 is the oracle for its behaviour.

| File | What |
|---|---|
| `src/lib.rs` | Calculator: typing, operators, memory, history records |
| `src/keys.rs` | keypads as data tables (per mode, base and shift layer) and key ids |
| `src/formula.rs` | the formula parser and evaluator |
| `src/math.rs` | transcendental functions on 64-digit decimals |
| `src/radix.rs` | bases, word sizes, bit operations |
| `src/units/`, `src/currency/` | unit and currency tables, built-in rates, rate merging |
| `src/format.rs`, `src/history.rs` | number format and settings (QCalc JSON), history CSV |
| `src/i18n/` | interface strings, unit and currency names |

```sh
cargo test -p glasslet-calc-core
```

---

[Glasslet Calc](../glasslet-calc/README-ko.md)와 `glasslet-cli calc`의 엔진이에요. UI 의존성 없이 모든 규칙을 담고, 단위 테스트가 있어요. 동작의 기준은 QCalc 0.13.7이에요.
