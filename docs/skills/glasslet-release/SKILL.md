---
name: glasslet-release
description: Glasslet Suite 릴리스 절차(버전 올림부터 게시·사이트·한 줄 설치까지). "릴리스 하자", "X.Y.Z 내자", "패키지 내자"처럼 Glasslet 새 판을 낼 때 쓴다. 저장소 ~/work/glasslet, gofu에서.
---

# Glasslet 릴리스

근거 문서: `DEVELOP.md` "릴리스"(1~9단계), `docs/E2E-TEST.md`(설치 시험), `docs/MOBILE-BUILD.md`(APK). 이 스킬은 그 절차를 실제로 돌릴 때의 순서, 명령, 함정을 모은 것이다. 문서와 다르면 문서가 기준이고, 다른 점은 문서를 고친다.

## 0. 범위와 승인

- "릴리스 하자"는 1~9단계 전부에 대한 승인이다. devel·main push, 태그, 게시, 사이트 배포까지 포함한다. 단 사용자 데스크톱에서 앱을 띄우는 일과 실제 구글 로그인은 계정 주인(기현님)이 한다.
- 범위: `git log --oneline vPREV..devel`. 로컬에만 있는 커밋(`git log origin/devel..devel`)은 먼저 push한다. 다른 저장소(UNIM 등)의 수정은 싣지 않는다.
- 브랜치 쪽 변경이 devel에 없으면 `for b in $(git for-each-ref --format='%(refname:short)' refs/remotes/origin refs/heads); do git rev-list --count devel..$b; done`로 빠진 수정이 없는지 본다.
- 새 기능이 e2e 시나리오의 키를 바꿨으면(`tools/e2e/e2e.py`, `docs/E2E-TEST.md` 표) 함께 고친다. 0.4.5: Calc F2 제거로 시나리오를 Ctrl+,·F6으로 교체.

## 1. 경고와 테스트

```sh
tools/warnings.sh        # 마지막 줄 warnings: 0. 15~25분. 끝나기 전에 Cargo.toml을 고치지 않는다
cargo test --workspace
```
- 둘 다 오래 걸린다. 백그라운드로 돌리고 로그 파일의 `exit` 줄을 기다린다.
- 경고는 원인을 고친다. `#[allow]`·`-A` 금지.

## 2. 버전 (예: 0.4.4 → 0.4.5)

```sh
sed -i '0,/^version = "OLD"/s//version = "NEW"/' Cargo.toml mobile/{calc,memo,clock,day,todo}/rust/Cargo.toml
for a in calc memo clock day todo; do f=mobile/$a/android/app/build.gradle
  c=$(grep -oP 'versionCode \K\d+' $f)
  sed -i "s/versionCode $c/versionCode $((c+1))/; s/versionName \"OLD\"/versionName \"NEW\"/" $f; done
sed -i 's/OLD/NEW/g' packaging/android/release-apks.sh packaging/windows/glasslet-suite.wxs README.md README-en.md
# 모든 packaging/*.metainfo.xml 맨 위에 <release version="NEW" date="YYYY-MM-DD"/>
cargo update -w --offline; for a in calc memo clock day todo; do (cd mobile/$a/rust && cargo update -w --offline); done
tools/licenses/gen.sh    # THIRD-PARTY-LICENSES.txt
```
- `mobile/spike0`는 손대지 않는다(릴리스 대상 아님, versionName 0.0.0).
- versionCode는 앱마다 다르다(같은 수로 맞추지 않는다). 하나씩 1 올린다.
- sed의 점은 `0\.4\.4`처럼 이스케이프한다.

## 3. 문서

- `CHANGELOG.md`·`CHANGELOG-en.md`: `[Unreleased]` 아래 내용을 `## [NEW] 날짜`로 옮기고 첫 줄에 요약과 패키지 목록, 다음 줄에 「확인 환경」(시험 뒤 채움)과 「미확인」. 명사형 종결, 건조체. 릴리스 노트는 `CHANGELOG.md`의 이 절에서 나온다.
- `ROADMAP.md`·`ROADMAP-en.md`: `## NEW: 제목 (날짜)` 절, 릴리스 단계 1~6, 7, 8~9를 체크박스로.
- 커밋 전 한국어 문서는 `humanize-scan`으로 점검.
- 커밋: `release: NEW version bump and changelog section`. devel push.

## 4. 비밀

```sh
gh secret list | grep GLASSLET_GOOGLE_CLIENT_JSON   # 없으면 release.yml이 멈춘다
ls .secrets/google-client.json                       # 없으면 APK가 구글 클라이언트 없이 빌드된다
```

## 5. CI 시험 빌드

```sh
gh workflow run release.yml --ref devel
gh run list --workflow release.yml -L 1        # id
gh run watch <id> --exit-status               # 백그라운드로
gh run download <id> -D target-audit/pkg-<sha>
```
- 시험 빌드는 릴리스를 만들지 않는다. 패키지는 artifact로만 남는다.
- APK는 gofu(릴리스 키가 있는 기기)에서 `sh mobile/<앱>/build.sh`. 출력은 `mobile/<앱>/android/app/build/outputs/apk/release/app-release.apk`. 다른 곳에 모아 두면(`~/work/glasslet-apk-out/NEW`) 8단계에서 `--no-build`로 쓴다.

## 6. 설치 시험 (CI 초록만으로 넘기지 않는다)

`docs/E2E-TEST.md`대로. 패키지마다 버전, 내장 구글 클라이언트(`strings <바이너리> | grep -c apps.googleusercontent.com`), 창 크기, 자료 폴더.

| 형식 | 명령 | 기대 |
|---|---|---|
| deb | `tools/e2e/linux/run.sh ubuntu $P/glasslet-suite_*_amd64.deb target-audit/e2e-ubuntu-en` (+ `E2E_LANG=ko_KR.UTF-8` ko) | 39/39 |
| rpm | `tools/e2e/linux/run.sh fedora $P/glasslet-suite-*.rpm target-audit/e2e-fedora-kwin` (KWin은 smoke 16/16), `COMPOSITOR=sway` 39/39 | |
| Flatpak | CI 번들: `flatpak build-import-bundle $W/repo $P/*.flatpak` 뒤 `tools/e2e/linux/flatpak.sh $W` | 다섯 앱 실행, Calc 36, Todo N 저장 |
| MSI | `python3 tools/e2e/windows/e2e-win.py $P/GlassletSuite-*.msi target-audit/e2e-win` | VM win11 |
| APK | 에뮬레이터 `glasslet35` 띄우고 `tools/e2e/android/e2e-android.py emulator-5560 <APK_DIR> target-audit/e2e-android` | 21/21 |

함정:
- e2e는 모두 격리 안에서 돈다(컨테이너, `tools/iso/iso.sh`, 별도 `FLATPAK_USER_DIR`). 사용자 데스크톱·UNIM에 닿지 않게 한다. 끝나면 띄운 프로세스를 PID로 끄고 `pgrep -a unim` 확인.
- KDE 런타임 첫 복사는 15분 넘게 걸린다.
- Windows VM: 기현님 스티커 메모가 있다(스크립트가 창을 최소화). 잠금 화면이면 멈춘다. 해제는 기현님만.
- Android 입력기는 영문을 한글로 조합한다. 시험 글은 숫자와 괄호만.
- `install.sh`를 gofu 자체에서 돌리지 않는다(설치된 판을 덮는다).
- 결과에서 FAIL·NOTE는 시험 도구 탓과 앱 탓을 가린다. 앱 탓이면 고치고 1단계부터 다시.

## 7. 실제 계정 로그인과 동기화

- 계정 주인이 설치한 패키지(gofu deb 등)에서 직접 한다. 시험 세션은 로그인·동기화를 누르지 않는다.
- gofu에 새 deb 설치: 받은 deb의 해시를 확인하고 `sudo apt install ./…deb`. 앱 재시작과 동기화 확인은 기현님에게 요청한다.
- 결과를 CHANGELOG「확인 환경」과 ROADMAP 7단계에 적는다. 못 했으면 「미확인」에 적는다.

## 8. 태그와 게시

```sh
git checkout main && git merge --ff-only devel && git push origin main && git checkout devel
git tag -a vNEW -m "Glasslet NEW" && git push origin vNEW
gh run watch $(gh run list --workflow release.yml -L 1 --json databaseId -q '.[0].databaseId') --exit-status
packaging/android/release-apks.sh vNEW --no-build   # 6에서 시험한 APK면 --no-build
gh release view vNEW --json assets -q '.assets[].name'    # 10개: deb rpm flatpak msi zip? APK 5 SHA256SUMS
gh release download vNEW -D target-audit/rel-NEW && (cd target-audit/rel-NEW && sha256sum -c SHA256SUMS)
```
- `--no-build`를 쓰려면 `mobile/<앱>/.../app-release.apk`가 6단계에서 시험한 그 파일이어야 한다(그 뒤 다시 빌드하지 않는다).
- 태그 뒤 devel에 ROADMAP 8~9단계 커밋.

## 9. 한 줄 설치와 사이트

- `install.sh`·`install.ps1`은 최신 릴리스를 스스로 찾는다. 확인: `docker run --rm ubuntu:26.04 sh -c 'apt-get update -qq && apt-get install -yqq curl >/dev/null && curl -fsSL https://glasslet.atit.app/install.sh | sh && dpkg -s glasslet-suite | grep Version'`.
- `skills/glasslet`이 바뀌었으면 `tools/install/pin-skill.sh vNEW`, 커밋.
- 사이트 `~/work/atit-inc/glasslet-site/`: 먼저 `~/backup/glasslet-site-YYYYMMDD-NEW/`에 백업. `public/` 안의 판 번호(히어로 kicker, 설치 탭 파일 이름, 소식 카드)를 NEW로, 네 스크립트를 `public/`에 다시 복사, `npx wrangler deploy`. 배포 버전 id와 롤백 id를 기록한다.

## 끝나면

- 메모리 `release-X-Y-Z.md`(태그 커밋, 릴리스 시각, 자산 수, 시험 결과, 미확인)와 MEMORY.md 한 줄.
- Plaza 피드 한 줄(`plaza-write`).
- 스레드 보고: 릴리스 링크, 확인 환경, 미확인.
