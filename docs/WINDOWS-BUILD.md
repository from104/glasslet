# Windows 빌드 노하우

2026-12-07에 시험용 MSI를 세 번 만들고 Windows 버그 하나를 잡으며 알게 된 것. 패키지 설계는 `PACKAGING-PLAN.md`, VM 시험 방법은 `TEST-REPORT-2026-12-06.md`에 있다.

## 1. 시험용 MSI는 gofu에서 명령 하나로 만든다

```sh
packaging/windows/msi-in-vm.py        # 커밋된 HEAD로 만든다
```

결과는 `target-audit/msi-<hash>/` 아래에 생긴다. 파일 이름은 `GlassletSuite-<버전>-devel-<hash>-<날짜>-x86_64.msi`이고, `split/` 폴더에 17 MiB 분할 zip이 함께 만들어진다. 한 번 돌리는 데 5~8분 걸린다.

- **CI(`release.yml` workflow_dispatch)를 쓰지 않는 이유:** CI에는 `GLASSLET_GOOGLE_CLIENT` 비밀이 없다. 그래서 CI로 만든 MSI는 Day·Todo·Memo 구글 로그인이 "이 빌드에서는 쓸 수 없음"으로 나온다. CI를 쓰려면 devel을 푸시해야 한다는 점도 걸린다.
- **소스는 `git archive HEAD`로만 꺼낸다.** 같은 체크아웃에서 다른 세션이 커밋하지 않은 작업을 하고 있을 수 있다. 작업 트리(`git ls-files -co`)를 쓰면 그 작업이 섞인다.
- **실행 파일은 교차 빌드한다:** `x86_64-pc-windows-gnu`로 6개(calc, memo, clock, day, todo, cli)를 만든다. 내보낸 트리에는 `.secrets/`가 없다. 그래서 `GLASSLET_GOOGLE_CLIENT`를 꼭 지정해야 한다. 빠뜨리면 `build.rs`가 경고 없이 빈 클라이언트를 넣는다. 들어갔는지는 `grep -c -a apps.googleusercontent.com glasslet-day.exe`가 1인지로 확인한다.
- **WiX는 win11 VM 안에서 돌린다.** WiX 4 이후로는 msi.dll이 있어야 하므로 Linux에서는 못 돌린다.
  - VM에는 .NET 6 런타임만 있고 SDK가 없다. 그래서 `dotnet tool install`을 쓸 수 없다.
  - 대신 nuget의 `wix.5.0.2.nupkg`를 풀어 `dotnet wix.dll build …`로 실행한다. UI 확장은 `-ext …\WixToolset.UI.wixext.dll`로 DLL 경로를 직접 준다.
  - 받은 nupkg는 `target-audit/wix-cache/`에 둔다.
- **VM과 파일 주고받기:**
  - 보낼 때: virbr0(`192.168.122.1`)에 잠깐 띄운 HTTP 서버를 VM이 `Invoke-WebRequest`로 받는다.
  - 가져올 때: 게스트 에이전트의 `guest-file-read`를 쓴다. 한 번에 1 MiB씩 읽어야 한다. 4 MiB로 읽으면 virsh가 실패한다.
  - 게스트 에이전트 명령은 로그인 없이 SYSTEM으로 돈다. 그래서 PIN 잠금 화면 상태에서도 빌드할 수 있다.
- **전달은 분할 zip으로 한다.**
  - MSI는 약 35 MB다. gnu 실행 파일이 msvc보다 커서 예전 CI판(17.7 MB)보다 크다.
  - 프로젝트 폴더는 파일 하나에 20 MiB까지다. 그래서 `zip -0 -s 17m`으로 나누고 7-Zip으로 연다. MSI는 이미 압축돼 있어 다시 압축해도 줄지 않는다.
  - 기현님은 MSI를 바로 받지 못한 적이 있다. 그래서 zip으로 준다.
- **설치 시험은 기본으로 하지 않는다**(기현님, 2026-12-07). 하라고 할 때만 `msiexec /i … /qn /l*v`를 SYSTEM으로 돌린다.
  - 0.2.1 위에 설치하면 같은 UpgradeCode라 0.3.0으로 바뀐다(확인함).
  - 앱 화면을 띄우는 건 기현님의 PIN 로그인이 있어야 한다.
- **MSI에는 구글 OAuth 클라이언트가 들어 있다.** 시험용으로만 쓰고 공개 배포하지 않는다.

## 2. Windows에서 링크를 `explorer <url>`로 열지 않는다

- **증상:** Windows판에서 구글 로그인 버튼을 누르면 브라우저 대신 파일 탐색기가 떴다.
- **원인:** `glasslet_shell::open_url`이 Windows에서 `explorer <url>`을 실행했다. explorer.exe는 쉼표, 따옴표, 길이 같은 것을 자기 방식으로 해석한다. 그래서 짧은 주소는 열리지만, 쿼리가 긴 OAuth 주소는 탐색기 창(문서 폴더)으로 떨어진다.
- **해결(b2a62f0):** `ShellExecuteW(…, "open", url, …)`로 기본 브라우저에 넘긴다. windows-sys 기능 `Win32_UI_Shell`과 `Win32_UI_WindowsAndMessaging`을 쓴다. 폴더 경로를 줘도 탐색기로 열린다.
- **교훈:** Windows에서 외부 프로그램에 URL을 넘길 때는 셸 API를 쓴다. `cmd /c start`는 `&` 때문에, `explorer`는 위 이유로 깨진다. 짧은 주소로만 시험하면 이런 버그가 숨는다. 링크 여는 코드를 고치면 쿼리가 긴 주소로도 확인한다.
