# 릴리스 테스트 슈트

[English](REAL-DEVICE-TEST-en.md)

릴리스 직전, 게시할 바로 그 패키지를 새 환경에 설치해 자동으로 확인하는 절차. 환경은 Linux가 Docker, Android가 gofu의 에뮬레이터, Windows가 `wintest` 가상 머신이다. 이 환경의 통과를 정식 결과로 센다.

```sh
tools/e2e/suite.sh NEW OLD OUT [시험...]
```

`NEW`는 게시할 패키지, `OLD`는 직전 릴리스의 패키지 폴더다. 각 폴더에 deb, rpm, msi와 앱별 APK(`calc.apk` 등)를 한데 둔다. Flatpak은 `NEW`에만 있으면 된다.

## 시험

| 이름 | 환경 | 확인하는 것 |
|---|---|---|
| `upgrade` | Ubuntu, Fedora 컨테이너 | 이전 판에서 올리기, CLI 계산, 제거 |
| `deb-ko`, `deb-en` | Ubuntu 컨테이너, sway | 다섯 앱의 시나리오, 짧은 팁, 창 크기, 밝은 화면과 어두운 화면 |
| `rpm-sway`, `rpm-kwin` | Fedora 컨테이너 | sway는 위와 같음, KWin은 실행 확인 |
| `flatpak` | 별도 사용자 설치 | 다섯 앱 실행, Todo 추가 |
| `phone` | `glasslet35` | 위젯 카운트다운, 이전 판에서 올린 뒤 메모 보존, 앱별 시나리오, 뒤로 가기, 잠긴 화면의 타이머 울림과 끄기 |
| `tablet` | `qcalc35tab` | 위와 같음(위젯 카운트다운 제외) |
| `windows` | VC++ 런타임이 없는 Windows 11 | 새 설치, 다섯 앱 실행과 입력 |
| `desktop` | 같은 가상 머신, 깨끗한 상태에서 | 이전 판에서 올리기와 파일 보존, 첫 창 위치, 최대화, 최대화한 채 닫았다 열기, Clock과 Memo의 트레이, Memo 목록 15번 다시 열기 |

## 규칙

- 시험은 하나씩 차례로 돈다. 동시에 돌리면 키와 화면이 늦어 거짓 실패가 난다.
- 실패한 시험은 한 번 더 돈다. 두 번째에 통과하면 `PASS`가 아니라 `FLAKY`로 적고 원인을 본다.
- 에뮬레이터는 `-read-only`로 켜서 바뀐 것을 버린다. 가상 머신은 `glasslet-suite`만 쓴다.
- 결과는 `OUT/summary.tsv`, 시험별 기록과 화면은 `OUT/<시험>-<회차>/`, 시험한 파일의 해시는 `OUT/SHA256SUMS`에 남는다.
- 사용자의 바탕화면, PC, 휴대폰, Google 계정은 쓰지 않는다.

## 이 슈트가 확인하지 않는 것

- 알림 권한을 허용하지 않은 Android에서 울리는 알람(시험은 권한을 허용하고 돈다)
- 실제 Google 계정 동기화
- 제조사가 바꾼 Android의 절전과 잠금 화면, 실제 스피커와 진동
- 실제 GNOME 바탕화면의 트레이, 모니터 여러 대와 화면 배율이 섞인 Windows
