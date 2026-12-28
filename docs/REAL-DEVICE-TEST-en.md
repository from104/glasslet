# Release test suite

[한국어](REAL-DEVICE-TEST.md)

Installs the exact packages to be published in fresh environments and checks them automatically, right before a release. Linux runs in Docker, Android in the emulator on gofu, Windows in a `wintest` virtual machine. A pass in these environments is the formal result.

```sh
tools/e2e/suite.sh NEW OLD OUT [lane...]
```

`NEW` is the folder of the packages to publish, `OLD` that of the last release. Each holds the deb, rpm, msi and one APK per app (`calc.apk` and so on). The Flatpak is needed in `NEW` only.

## Lanes

| Name | Environment | Checks |
|---|---|---|
| `upgrade` | Ubuntu and Fedora containers | Upgrade from the last release, a CLI calculation, removal |
| `deb-ko`, `deb-en` | Ubuntu container, sway | Scenarios of the five apps, short tips, window sizes, light and dark look |
| `rpm-sway`, `rpm-kwin` | Fedora container | sway: as above. KWin: the apps start |
| `flatpak` | A separate user installation | The five apps start, Todo adds a task |
| `phone` | `glasslet35` | Widget countdown, memo kept over the upgrade, scenarios per app, Back, a timer ringing on the locked screen and turning it off |
| `tablet` | `qcalc35tab` | As above, without the widget countdown |
| `windows` | Windows 11 without the VC++ runtime | Fresh install, the five apps start and take input |
| `desktop` | The same virtual machine, reset | Upgrade and kept files, first window place, maximize, close while maximized and reopen, the tray of Clock and Memo, the Memo list reopened 15 times |

## Rules

- Lanes run one after another. Run together, keys and screens lag and give false failures.
- A failed lane runs once more. Passing only the second time is `FLAKY`, not `PASS`, and its cause is looked into.
- Emulators start with `-read-only`, so every change is thrown away. The only virtual machine used is `glasslet-suite`.
- Results are in `OUT/summary.tsv`, logs and screenshots per lane in `OUT/<lane>-<try>/`, and hashes of the tested files in `OUT/SHA256SUMS`.
- The user's desktop, PC, phone and Google account are not used.

## Not checked by this suite

- Alarms on Android without the notification permission (the lanes grant it)
- Sync with a real Google account
- Power saving and lock screens changed by phone makers, real speakers and vibration
- The tray of a real GNOME desktop, Windows with several monitors or mixed scaling
