# Google 로그인 (웹 브라우저만으로)

2026-12-05. 기현님: "구글 동기화하는 방법을 웹에서 되도록 고쳐줘".

## 문제

지금까지 Memo·Todo·Day·설정 동기화는 로그인 전에 **사람마다 자기 Google Cloud 프로젝트에서 OAuth 클라이언트를 만들어 `client_secret_….json`을 받아 두어야** 했다(Help 4단계). 브라우저 로그인(127.0.0.1 루프백 + PKCE)은 이미 있었지만, 클라이언트 파일이 없으면 시작조차 못 했다. 근본 원인은 앱이 자기 OAuth 클라이언트를 갖고 있지 않다는 것.

## 해결

- Suite 전용 **"데스크톱 앱" 유형 OAuth 클라이언트**를 Google Cloud 프로젝트(from104@atit.dev)에 두고, 빌드할 때 실행파일에 넣는다 (`crates/glasslet-google/build.rs`).
  - 원본: `$GLASSLET_GOOGLE_CLIENT`(경로) 또는 `<repo>/.secrets/google-client.json`. **git에 넣지 않는다** (`.gitignore`의 `/.secrets/`).
  - 없으면 빌드는 그대로 되고, 예전처럼 클라이언트 파일을 요구한다.
- `oauth::load_client`: 사람이 준 클라이언트 파일이 있으면 그것(자기 프로젝트를 쓰고 싶은 사람), 없으면 내장 클라이언트. `oauth::has_client`가 둘 다 본다.
- 앱(Memo·Todo·Day)과 `glasslet-cli … sync google`은 내장 클라이언트가 있으면 Downloads에서 파일을 찾지 않고 바로 브라우저를 연다. `--client FILE`은 계속 덮어쓰기용으로 남는다.

## 비밀값에 대해

Google은 설치형(데스크톱) 앱의 client secret을 비밀로 취급하지 않는다(실행파일에서 꺼낼 수 있음을 전제). 보안은 루프백 리디렉트 + PKCE(S256) + state가 맡는다. 그래도 저장소·로그·채팅에는 남기지 않는다.

## 콘솔 설정 (프로젝트 쪽)

- OAuth 클라이언트 유형: **데스크톱 앱** (리디렉트 URI 등록 불필요, 127.0.0.1 임의 포트 허용).
- 사용 API: Google Drive API, Google Calendar API, Google Tasks API.
- 동의 화면 범위: `drive.appdata`, `calendar`, `tasks`.
- 동의 화면이 **테스트** 상태면 등록한 테스트 사용자만 로그인되고 refresh token이 **7일 뒤 만료**된다. 다른 사람·장기 사용은 **프로덕션 게시**가 필요(미인증 앱 경고 화면, 100명 한도; 민감 범위 calendar·tasks는 정식 인증 심사 대상).

### 현재 설정 (2026-12-06)

- 프로젝트: **glasslet-suite** (`hidden-bruin-516817-i2`, atit.dev 조직).
- 동의 화면: 2026-12-06 **프로덕션 게시**, 미인증(경고 화면 표시, 사용자 100명 한도).
- 홈페이지·개인정보처리방침·약관: https://atit.dev/glasslet/ · https://atit.dev/glasslet/privacy · https://atit.dev/glasslet/terms
  - 소스 `~/work/atit-inc/site/glasslet/`, Cloudflare Pages 프로젝트 `atit-landing` (`cd ~/work/atit-inc && npx wrangler pages deploy --branch main`).
- 클라이언트 점검(비대화식): 인증 URL에 `invalid_client` 없음, 토큰 엔드포인트가 가짜 code에 `invalid_grant` 응답 = ID·secret 유효.

## 빌드

```sh
mkdir -p .secrets && cp ~/Downloads/client_secret_….json .secrets/google-client.json
cargo build --release   # 내장됨
```
CI·Flatpak·Windows 패키지 빌드도 같은 파일(또는 `GLASSLET_GOOGLE_CLIENT`)을 빌드 환경에 넣어야 내장된다.
