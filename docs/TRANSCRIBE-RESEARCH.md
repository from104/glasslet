# Glasslet 받아쓰기 앱 조사

녹음 파일 전사와 끝없는 실시간 받아쓰기를 하는 새 앱 Glasslet Scribe(`glasslet-scribe`, 이름은 2026-12-17 기현님 결정)이 경쟁력이 있는지 본다. 조사일 2026-12-16. 착수 전 조사다. 0.4.x는 다듬기다. Clip은 만들지 않기로 해서(2026-12-17) 이 앱이 다음 새 앱 후보다. "미확인"은 문서만 보고 직접 재지 않은 항목이다. 출처는 끝에 둔다. 6장 계획은 2026-12-17 기현님 요구를 넣고 Antigravity(agy) 교차 검증과 transcribe.cpp 0.6.0 소스 확인을 반영했다.

## 1. 결론

- 만들 만하다. 단 "또 하나의 받아쓰기 앱"으로는 약하고, **설치형·로컬·무제한·CLI** 조합이 차별점이다. 국내 주력 서비스(클로바노트, 다글로)는 모두 서버 전사에 월 시간 제한이 있다. 로컬 앱(Handy, Superwhisper, MacWhisper)은 영어·Mac 중심이고 한국어 품질을 내세우지 않는다.
- 엔진은 새로 만들지 않는다. UNIM `unim-voice`의 엔진 계층(transcribe.cpp + Cohere Transcribe 2.0 Nano Q4_K_M)을 그대로 쓴다. 한국어 CER과 CPU 속도는 UNIM에서 이미 쟀다(4장).
- 모델은 패키지에 넣지 않는다. 335MB라 스위트의 "작고 가벼움"과 맞지 않는다. UNIM처럼 첫 실행 때 동의 후 내려받는다(앱 본체는 작게 유지).
- 약점: 화자 분리 없음, 모델 자체 스트리밍 없음(VAD 구간 분할로 대신), 휴대폰 속도 미측정. 회의록 시장(요약·화자 분리)과 정면으로 붙지 않는다.

## 2. 시장과 경쟁

### 2.1 국내

| 제품 | 처리 | 무료 | 유료 | 비고 |
|---|---|---|---|---|
| 클로바노트 (네이버) | 서버 | 월 300분 (데이터 제공 동의 시 600분), 1회 180분 | 개인 유료 없음. 기업용(네이버웍스) 월 2만 원부터 | 요약 월 15회. 2026 로드맵에 화자 자동 식별, 하반기 실시간 인식 |
| 다글로 (액션파워) | 서버 | 월 4시간 | Pro 월 14,900원, Premium 24,900원 | 유튜브 링크 전사, 요약·번역은 크레딧 |
| 티로 등 회의록 서비스 | 서버 | 제한적 | 구독 | 회의 요약 중심 |

- 공통점: 음성이 서버로 간다. 월 시간 제한이 있다. 회의록·요약이 주 기능이다.
- 빈자리: "녹음 파일을 오프라인으로, 시간 제한 없이" 푸는 한국어 앱. 보안 때문에 외부 전송이 막힌 회사(사내 회의, 상담, 의료, 법률)에서 수요가 있다고 본다(수요 규모는 미확인).

### 2.2 해외

| 제품 | 처리 | 가격 | 비고 |
|---|---|---|---|
| Otter.ai | 서버 | 무료 월 300분(1회 30분), Pro 연 $99.96 | 회의 봇 중심. 한국어 지원 미확인 |
| Superwhisper | 로컬(Whisper·Parakeet) + 클라우드 | 월 $8.49, 평생 $249.99 | Mac 중심. Windows·Android는 미성숙 |
| Handy | 로컬 | 무료, MIT | Tauri, Linux·Windows·Mac. transcribe.cpp와 같은 handy-computer 쪽 |
| MacWhisper, Buzz, VoiceInk 등 | 로컬(Whisper) | 일회성 결제 또는 무료 | 대부분 Mac, 파일 전사 위주 |

- 로컬 받아쓰기 시장은 Mac에 몰려 있다. Linux·Windows에서 한국어를 잘하는 로컬 앱은 드물다.
- 경쟁 우위로 삼을 것: Linux 1급 지원, 한국어 기본, 받아쓰기와 파일 전사를 한 앱에서, CLI.

### 2.3 OS 기본 기능

| 기능 | 한국어 | 한계 |
|---|---|---|
| Windows 음성 입력(Win+H) | 클라우드 모드에서 지원. 오프라인 언어 팩의 한국어 포함 여부 미확인 | 기본은 클라우드 전송. 파일 전사 없음. 긴 받아쓰기에서 문맥이 끊김 |
| macOS 받아쓰기 | 지원 | 파일 전사 없음. Linux 없음 |
| Galaxy AI 녹음 전사 | 지원(삼성 기기 한정) | 삼성 기기와 녹음 앱 안에서만 |
| Linux | 기본 기능 없음 | — |

- OS 기능은 "지금 말하는 것"만 받는다. 녹음 파일, 긴 연속 받아쓰기, 결과 관리는 빈자리다. Linux는 아예 비어 있다.

### 2.4 "사람들이 많이 쓸까"

- 대중 규모(클로바노트급)는 어렵다. 무료 서버 서비스가 이미 충분히 좋고, 일반 사용자는 모델을 내려받는 단계에서 이탈한다.
- 좁지만 확실한 층은 있다: 외부 전송이 금지된 직장인, Linux 사용자, 시간 제한이 불편한 다량 사용자(강의·인터뷰 녹음), 에이전트로 전사를 자동화하려는 개발자.
- 판단: 스위트에 들어가는 실용 앱으로는 충분하다. 단독 흥행 상품으로 기대하지 않는다.

## 3. 모델: Cohere Transcribe 2.0 Nano

| 항목 | 값 |
|---|---|
| 공개 | 2026-12-07, Cohere |
| 크기 | 4.5억 파라미터 |
| 라이선스 | Apache-2.0 (원본·GGUF 모두) |
| 언어 | 14개, 한국어 포함 |
| GGUF 파일 | Q4_K_M 335MB, Q5_K_M 386MB, Q6_K 421MB, Q8_0 528MB, BF16 942MB |
| 스트리밍 | 모델 자체 스트리밍 없음. 35초 넘는 음성은 조용한 곳에서 잘라 넣는다 |
| 화자 분리 | 없음 |
| 단어 타임스탬프 | 있음. 양자화에 민감해 Q8_0 이상 권장(Q4_K_M은 자막용으로 부족할 수 있음) |
| 단어목록(사용자 어휘) | 없음. UNIM에서도 무시됨을 확인 |

- 라이선스: Apache-2.0이라 앱과 함께 배포, 상업 이용, 미러 모두 된다. 필요한 것은 LICENSE·NOTICE 고지뿐이다. Glasslet(MIT)과 충돌 없음. 엔진 transcribe.cpp는 MIT(ggml, Silero VAD, miniz 포함, 모두 MIT).
- 크기와 스위트 원칙: 지금 앱 하나가 수 MB다. 335MB를 패키지에 넣으면 스위트 전체보다 커진다. 그래서 모델은 받기 방식으로 둔다. 앱 본체는 transcribe.cpp 정적 링크로 수 MB가 늘어나는 정도(정확한 크기는 빌드해서 잰다).
- 대안 모델: 낮은 사양용으로 Zipformer Korean int8(약 76MB, sherpa-onnx, 스트리밍 가능). UNIM 카탈로그에 이미 있다. 정확도는 Nano보다 낮다(UNIM 실측 수치 없음, 미확인).

## 4. 한국어 정확도와 CPU 비용

UNIM의 실측(`unim/docs/dev/architecture/voice-knowhow.md`)에서 옮긴다. FLEURS 한국어 10문장, CER은 낮을수록 좋고 RTF는 1보다 작으면 실시간보다 빠르다.

| 모델 | CER | CPU RTF | 비고 |
|---|---|---|---|
| Cohere 2.0 Nano Q8_0 | 10.0% | Qwen보다 3~4배 빠름 (약 0.06~0.1 추정) | 2026-12-08, gofu |
| Qwen3-ASR 0.6B Q8_0 | 11.8% | 0.21~0.30 | gofu CPU |
| whisper-large-v3-turbo Q8_0 | 10.7% | 약 0.74 (gofu), 0.89~1.30 (i3-10100) | 낮은 사양 PC에서 겨우 실시간 |

- 위 CER은 Q8_0으로 잰 값이다. UNIM이 배포하는 Q4_K_M의 CER은 따로 재지 않았다(미확인).
- Nano는 UNIM 0.5.0부터 CPU 기본 모델이다. 기현님 실사용 평가는 "아주 쓸 만함".
- 낮은 사양 PC: i3-10100에서 whisper-turbo가 RTF 1 안팎이었다. Nano는 그보다 7~10배 가볍게 도는 것으로 보아 같은 PC에서 RTF 0.1~0.2대로 추정한다. 직접 재지 않았다(미확인). 착수 전 회사 PC에서 Q4_K_M으로 다시 잰다.
- 내장 그래픽: UHD 630에서 Vulkan이 CPU보다 약 2배 느렸다. 기본은 "별도 그래픽카드가 있을 때만 GPU"(UNIM과 같은 규칙).
- 휴대폰: 미측정. transcribe.cpp는 Android를 공식 대상으로 적지 않았지만 ggml CPU 경로는 arm64에서 돈다. Glasslet Android 빌드(cargo-ndk)에 얹어 중급 기기에서 RTF를 재야 한다. 실시간이 안 되면 휴대폰은 "녹음 후 전사"만 낸다.
- 숫자의 한계: 낭독 10문장이다. 잡음, 회의 녹음, 긴 파일은 따로 잰다. 개인 녹음은 숫자만 남기고 전사문은 어디에도 남기지 않는다(UNIM 규칙과 같다).

## 5. UNIM 엔진 재사용

### 5.1 지금 구조 (UNIM 0.5.0, `unim-voice`)

- `engine/mod.rs`: `SpeechEngine` trait — `recognize(&mut self, pcm: &[f32]) -> Recognized` (16kHz mono f32). 구현은 `transcribe_cpp`, `sherpa_onnx`(cargo feature).
- `vad.rs`: 에너지 VAD(잡음 바닥 추적, 시작 3배/유지 2배, 앞 0.3초·뒤 0.2초 여유, 25초 상한).
- `audio.rs`, `capture.rs`(Unix), `capture_win.rs`(WASAPI): 마이크 캡처.
- `download.rs`: 커밋 고정 + sha256 검증 + 이어받기 + 동의는 호출자 책임. 줄 단위 진행 출력.
- `postprocess.rs`: 후처리.
- 모델 카탈로그는 UNIM 코어 `src/voice_models.rs`(엔진·모델 id·커밋·sha256·크기·라이선스·고지).
- 의존: `unim-voice`가 `unim` 코어(config, voice_models)와 `unim-dbus`에 묶여 있다. 그대로는 Glasslet에서 못 쓴다.

### 5.2 재사용 방법

1. UNIM 쪽에서 `unim-asr`(가칭) 크레이트를 분리한다: `SpeechEngine`, 엔진 구현, VAD, 캡처, 다운로드, 카탈로그. UNIM 설정·D-Bus·IME 의존 없음. `unim-voice`는 그 위에 얇게 남는다.
2. Glasslet은 그 크레이트를 git 의존(커밋 고정)으로 가져온다. 소스 복사는 하지 않는다(두 곳에서 고치게 된다).
3. 모델 폴더는 따로 둔다. UNIM 폴더는 읽지 않는다(2026-12-17 기현님: UNIM과 연동하지 않음).
4. 상주 엔진 공유(UNIM 데몬에 붙기)는 하지 않는다. 앱이 직접 모델을 올린다. UNIM 없이도 돌아야 한다.

- 분리는 사실상 API 재설계다(gofu 소스 확인, 2026-12-17). 지금 빠진 것과 바꿀 것:
  - `recognize`에 호출별 옵션(언어, 취소 신호)과 진행률 콜백을 넣는다. 지금은 언어가 로드 때 정해진다(`transcribe_cpp.rs`).
  - `engine::load`가 경로만 보고 엔진·언어를 추론하는 방식을 명시 인자로 바꾼다.
  - `download.rs`의 `ExitCode`·`unim::config` 의존을 떼고 진행 콜백·취소를 받게 한다. 줄 규약 출력은 CLI 쪽 얇은 층으로 옮긴다.
  - 캡처(Unix, WASAPI)는 cargo feature로 분리한다. Android는 캡처를 앱 쪽(oboe/AAudio)에서 한다.
  - LangId 세션을 같은 크레이트에 넣는다.
  - sherpa feature는 빌드 때 GitHub에서 정적 라이브러리를 받아 오프라인 Flatpak·Android 빌드와 맞지 않는다. Glasslet 1차는 transcribe.cpp만 켠다.
- 모델 폴더: 공유하지 않고 Glasslet 자기 데이터 폴더에 받는다. UNIM 폴더는 찾지도 읽지도 않는다. 까닭: Flatpak 샌드박스와 Android에서 접근이 안 되고, 두 앱이 같은 파일을 받거나 지울 때 락이 없다.
- 카탈로그: 크레이트가 기본 목록을 갖고, 앱이 항목을 더할 수 있게 한다(자막용 Q8_0, LangId GGUF를 UNIM 일정과 무관하게). 기본 모델은 Nano Q4_K_M.
- 버전 제약: `transcribe-cpp =0.6.0`은 Rust 1.82 이상. Glasslet은 1.88, edition 2024라 문제없다.
- 경고 0 규칙: 분리 크레이트도 clippy 경고 0이어야 Glasslet CI를 통과한다.
- UNIM 작업은 UNIM 쪽 스레드로 넘긴다(agent-plaza). 실세션 음성 서비스·IME 서버를 시험으로 띄우지 않는다.

## 6. 스위트 정체성과 맞추기

> 6장은 조사 단계의 초안이다. 확정 설계는 [SCRIBE-DESIGN.md](SCRIBE-DESIGN.md)이고, 둘이 다르면 설계 문서를 따른다(CLI 종료 코드, 모델 폴더, SRT 나누기 등).

### 6.1 기능 범위 (1차)

기현님 요구(2026-12-17)를 반영한 범위다.

**입력 3종**

| 입력 | 처리 | 비고 |
|---|---|---|
| 실시간 녹음 | 마이크 → 16kHz mono → VAD 구간 → 인식. 구간이 차례로 붙는다 | 원본 음성은 선택 시에만 wav/opus로 저장 |
| 음성 파일 | wav, mp3, m4a(AAC), ogg(Vorbis), flac, opus | 끌어다 놓기·파일 선택. 진행률, 취소 |
| 동영상 파일 | mp4, mkv, webm, mov에서 오디오 트랙만 꺼낸다 | 트랙이 여럿이면 고른다(기본 첫 트랙) |

- 디코딩: symphonia(순수 Rust)가 기본. 되는 것: wav, mp3, flac, Vorbis, AAC-LC, ALAC, 컨테이너 mp4/m4a/mov·mkv/webm·ogg. 안 되는 것: Opus 전체, HE-AAC(SBR/PS), AC-3/E-AC-3.
  - Opus는 휴대폰 녹음과 webm에 흔해서 빼면 안 된다. libopus(BSD, 수백 KB)를 직접 묶어 디코딩한다. 원본 녹음을 opus로 저장할 때도 같은 라이브러리로 인코딩한다.
  - HE-AAC, AC-3 등 나머지는 시스템 `ffmpeg`로 넘긴다(deb/rpm). Flatpak은 `org.freedesktop.Platform.ffmpeg-full` 확장, Windows·Android는 넘길 곳이 없어 "지원하지 않는 형식"으로 안내한다. ffmpeg는 묶지 않는다(크기, 특허).
  - 트랙 번호는 앱이 매긴 순번 하나만 쓴다. ffmpeg로 넘길 때 `-map 0:a:<순번>`으로 바꾼다. `tracks` 명령으로 목록을 먼저 본다.
- 리샘플링·다운믹스: 모든 입력을 16kHz mono f32로 바꾼다(rubato 후보). UNIM `audio.rs`는 16kHz mono wav만 받으므로 이 단계는 새로 만든다.
- 구간 나누기
  - 실시간: UNIM 에너지 VAD. 단 10초 무음 자동 종료는 끈다(끝없는 받아쓰기). 구간 상한 25초.
  - 파일: transcribe.cpp 내장 Silero VAD로 구간을 나눈다(시작·끝 시각이 타임스탬프가 된다). cohere_v2 내장 35초 청커는 구간 시각을 돌려주지 않아 쓰지 않는다. 두 방식의 CER 차이는 착수 시 잰다.
- 파일 입력은 VAD로 구간을 나눠 인식한다(Cohere 35초 창). 구간의 시작·끝 시각이 그대로 타임스탬프가 된다.

**출력 4종**

| # | 형식 | 확장자 | 한 구간 모양 |
|---|---|---|---|
| 1 | SRT 자막 | `.srt` | 번호, `00:01:02,300 --> 00:01:05,800`, 본문, 빈 줄 |
| 2 | 절대 시각 텍스트 | `.txt` | `[2026-12-17 19:46:05] 본문` |
| 3 | 순번 텍스트 | `.txt` | `1. 본문` |
| 4 | 평문 | `.txt` | 본문만. 구간 사이는 줄바꿈(설정으로 한 문단 이어 붙이기) |

- 절대 시각의 기준점
  - 자동, 실시간 녹음: 녹음 시작 시각(시스템 시계).
  - 자동, 파일: 아래 순서로 처음 찾은 값.
    1. 컨테이너 메타데이터 `creation_time`(mp4 mvhd, mkv DateUTC 등). UTC로 해석한다. 일부 기기는 로컬 시각을 UTC 칸에 적으므로, 파일명 시각과 시간대만큼 어긋나면 경고한다. symphonia가 이 값을 내주는지는 미확인이라 컨테이너별 작은 파서가 필요할 수 있다.
    2. 파일명 속 시각(`20261217_194605`, `Recording 2026-12-17 19.46.05` 등 흔한 녹음 앱 형식). 로컬 시각으로 본다.
    3. 파일 수정 시각 − 재생 길이. 수정 시각은 보통 녹음이 끝난 시각이다. 복사·메신저 전송으로 바뀌기 쉬워 신뢰도가 가장 낮다. 이 값을 쓰면 화면과 CLI(stderr) 모두 경고한다.
    4. 모두 없으면 수동 입력을 요구한다(CLI는 오류 종료).
  - 수동: 기준 날짜·시각을 직접 넣는다(예: 회의 시작 14:00). 파일 메타데이터가 틀렸을 때 고친다.
  - 기준점 + 구간 오프셋 = 절대 시각. 표시는 시스템 시간대. 날짜는 늘 함께 적는다(자정을 넘겨도 모호하지 않게).
  - 자동으로 고른 기준과 그 출처(메타데이터/수정 시각)를 결과 화면에 보인다. 틀린 기준을 모르고 쓰지 않게.
- 한 결과에서 4가지 형식을 언제든 다시 내보낼 수 있다. 내부 저장은 구간 목록 JSON이고 형식은 내보낼 때 만든다.
  - 머리: 원본 경로, 길이, 기준 시각(RFC 3339, 오프셋 포함), 기준 출처(`recording`, `metadata`, `filename`, `mtime`, `manual`), 엔진, 모델, 언어 설정.
  - 구간: 순번, 시작·끝(초, 소수 셋째 자리), 언어, 본문.
- 파일 규칙: UTF-8(BOM 없음), 줄바꿈 LF. SRT만 CRLF 선택 가능(오래된 재생기용).
- 단어 단위 타임스탬프는 1차에서 쓰지 않는다(Q4_K_M에서 부정확).
- SRT 블록 길이: 자막 관례는 한 블록 1~7초, 2줄, 한 줄 약 40자다. VAD 구간은 25초까지 가므로 SRT로 내보낼 때 다시 나눈다. 문장 부호 → 글자 수 비례 순으로 자르고 시각은 글자 수로 나눠 준다(근사치). 정확한 자막이 필요하면 2차에서 Q8_0 + 단어 타임스탬프를 쓴다.

**설정**

| 항목 | 값 | 비고 |
|---|---|---|
| 주 언어 | Cohere 14개 언어 중 하나. 기본 한국어 | 엔진에 언어 힌트로 넘긴다 |
| 보조 언어 | 없음(기본) 또는 하나 | 아래 참고 |
| 엔진 | `auto`, `transcribe.cpp`, `sherpa-onnx` | UNIM과 같은 id |
| 모델 | 카탈로그 + `local:<파일>` | 카탈로그는 엔진 크레이트 기본 목록 + 앱 추가분, UNIM 폴더는 쓰지 않음 |
| 연산 장치 | 자동·GPU·CPU | 자동은 별도 그래픽카드가 있을 때만 GPU |
| 평문 구간 이음 | 줄바꿈 / 한 문단 | 출력 4번 |

- 보조 언어 방식(gofu 소스 확인, 2026-12-17)
  - transcribe.cpp의 cohere_v2는 실행마다 언어 힌트를 받는다(`RunOptions.language`, 비우면 auto). 그러나 판별한 언어도 토큰 확률도 돌려주지 않는다. 그래서 "주 언어로 인식하고 이상하면 보조 언어로 재인식"은 텍스트 겉모양으로만 판단하게 되고, ko 고정 시 영어가 한글 음차로 나오면 걸러내지 못한다. 이 방식은 버린다.
  - 채택: transcribe-cpp 0.6.0의 `LangIdSession`(ECAPA-TDNN VoxLingua107 GGUF, 별도 받기, 크기 미확인). `LangIdOptions.allowed`를 {주 언어, 보조 언어}로 좁혀 구간마다 언어를 먼저 정하고, 그 언어를 힌트로 ASR을 한 번만 돌린다. 비용은 LangId 한 번만 늘어난다.
  - 보조 언어가 없으면 LangId를 돌리지 않고 주 언어로 고정한다. LangId 모델이 없으면 보조 언어 설정을 잠그고 받기를 권한다.
  - 한 언어 전용 모델(Zipformer Korean 등)을 고르면 언어 설정을 잠그고 모델의 언어를 보인다. 카탈로그 항목에 지원 언어 목록을 둔다.
  - 한 문장 안에서 섞는 말(코드 스위칭)은 모델 한계(CS-FLEURS 21%)라 1차 목표가 아니다.
- 엔진·모델 선택 UI는 UNIM 설정 앱의 「음성 입력」과 같은 구성: 모델마다 크기·라이선스·권장 장치·설치 여부, 받기 전 동의, 이어받기, 지우기.

**그 밖**

- 결과는 목록으로 보관(로컬). 검색.
- Memo로 보내기: 결과를 새 메모로 만든다(`glasslet-memo` CLI 또는 공용 core 함수).
- 1차에서 빼는 것: 화자 분리, 요약, 번역, 클라우드 동기화.

### 6.2 CLI (에이전트용)

스위트 규칙대로 `glasslet-cli` 아래에 둔다(하위 명령 `scribe`).

```
glasslet-cli scribe file <경로|-> [--format srt|txt-time|txt-num|txt|json] [-o <경로>]
                                 [--base-time auto|<RFC3339>] [--require-base-time]
                                 [--lang ko] [--lang2 en] [--engine <id>] [--model <id>] [--device auto|gpu|cpu]
                                 [--track <n>] [--join lines|paragraph] [--no-save]
glasslet-cli scribe tracks <경로>
glasslet-cli scribe listen [--format …] [--mic <id>] [--until-silence <초>] [--keep-audio] [--no-save]
glasslet-cli scribe mics
glasslet-cli scribe export <기록 id> --format … [--base-time …] [-o <경로>]
glasslet-cli scribe history list|show|search <말>|delete <id>|to-memo <id>
glasslet-cli scribe model list|download <id> [--yes]|remove <id>
glasslet-cli scribe engine list
```

- 출력 규약: 결과는 stdout, 진행·경고는 stderr. `--format json`(구간마다 한 줄)은 모든 명령에 있다. 한 줄 모양: `{"i":1,"t0":12.300,"t1":15.800,"at":"2026-12-17T19:46:05+09:00","lang":"ko","text":"…"}`. `t0`/`t1`은 원본 처음부터 초.
- 저장: 기본으로 기록에 남기고 마지막에 stderr로 `id=<기록 id>`를 찍는다. `--no-save`면 남기지 않는다.
- 비대화형: 묻지 않는다. 모델이 없으면 오류로 끝나고, `model download`는 `--yes` 없이는 받지 않는다(동의). 진행 줄은 UNIM `--download-model` 탭 구분 규약을 따른다.
- 종료 코드: 0 성공, 1 일반 오류, 2 인자 오류, 3 모델 없음, 4 형식 미지원(ffmpeg 필요 포함), 5 마이크 없음, 6 기준 시각을 정하지 못함(`--require-base-time`), 7 지원하지 않는 언어, 130 중단(SIGINT).
- SIGINT: 지금 인식 중인 구간까지 마치고 내보낸 뒤 130으로 끝난다.
- stdin(`-`)은 형식을 내용으로 판별한다. 파일명·수정 시각이 없으므로 기준 시각은 메타데이터 또는 수동.
- 이 CLI가 차별점의 절반이다. 클로바노트·다글로는 로컬 CLI가 없다.

### 6.3 Glass UI

- 받아쓰기 중 파형 대신 음량 막대 하나(가볍게). 구간이 붙을 때 짧은 등장 애니메이션.
- 항상 위 + 작은 창 모드: 회의 중 화면 구석에 띄워 두는 용도.
- 6개 색조, 앱별 다크/라이트.

### 6.4 UNIM과 겹치는 부분

- UNIM 음성 입력: 커서 위치에 바로 넣는다(IME). 짧은 발화용.
- 이 앱: 긴 녹음, 파일, 결과 보관. 커서와 무관.
- 겹치지 않게 설명 문구를 정해 둔다. 두 앱은 실행 중 서로 연동하지 않는다. 모델도 각자 받는다.

## 7. 위험과 열린 질문

| 항목 | 내용 | 확인 방법 |
|---|---|---|
| 휴대폰 속도 | Nano Q4_K_M arm64 RTF 미측정 | Android 빌드 후 중급 기기 측정 |
| 긴 파일 정확도 | 낭독 10문장 기준만 있음 | 1시간 강의·회의 녹음으로 CER 측정(숫자만 기록) |
| 화자 분리 | 모델에 없음. 회의록 수요의 핵심 | 2차. sherpa-onnx 화자 분리 모델 검토 |
| 모델 받기 이탈 | 335MB 받기 전 이탈 | 첫 화면에서 크기·이유 설명, 이어받기 |
| 오디오·동영상 디코딩 | symphonia 코덱·컨테이너 범위, ffmpeg 넘김 조건 | 표본 파일로 형식별 확인 |
| 보조 언어 | LangId GGUF 크기, 짧은 구간 판별 정확도 | 한영 혼합 녹음으로 판별률·CER·시간 측정 |
| SRT 분할 | 글자 수 비례 시각의 오차 | 자막 표본으로 눈 확인 |
| 절대 시각 기준 | 녹음기·휴대폰별 `creation_time` 신뢰도와 UTC/로컬 혼용 | 기기별 표본 파일 |
| 엔진 크레이트 분리 | UNIM 쪽 작업 필요 | UNIM 스레드와 일정 맞춤 |

## 8. 다음 단계 (착수 시)

1. UNIM에서 엔진 크레이트 분리(UNIM 쪽).
2. i3-10100과 Android 중급 기기에서 Nano Q4_K_M RTF 측정.
3. CLI부터 만든다(`file`, `listen`). 창은 그 위에 얹는다.
4. Memo 보내기.

## 출처

- UNIM 저장소: `unim-voice/src/engine/mod.rs`, `src/voice_models.rs`, `docs/dev/architecture/voice-knowhow.md`, `voice-input-plan.md`, `LICENSES/transcribe-cpp-THIRD-PARTY.md` (2026-12-16 읽음)
- Cohere Transcribe 2.0: https://www.marktechpost.com/2026/12/09/cohere-transcribe-2-0-open-speech-recognition-model/ , https://techcrunch.com/2026/12/07/cohere-updates-its-open-source-transcription-model-launches-a-nano-version/
- Nano GGUF: https://huggingface.co/handy-computer/cohere-transcribe-2.0-nano-gguf
- transcribe.cpp: https://github.com/handy-computer/transcribe.cpp
- 클로바노트: https://subanana.com/ko/blog/clovanote-unlimited-alternatives (경쟁사 블로그, 네이버 도움말 인용)
- 다글로: https://subanana.com/ko/blog/%EB%8B%A4%EA%B8%80%EB%A1%9C-%ED%81%B4%EB%A1%9C%EB%B0%94%EB%85%B8%ED%8A%B8-%EB%B9%84%EA%B5%90 (경쟁사 블로그, 다글로 공식 요금표와 대조 못 함)
- Otter: https://tldv.io/blog/otter-pricing/
- Handy, Superwhisper: https://www.getvoibe.com/resources/handy-vs-superwhisper.md (경쟁사 글)
- Windows 음성 입력: https://voxbooster.com/ko/blog/voice-typing-windows-11/ (홍보성 글)
- Galaxy AI: https://www.samsung.com/uk/support/mobile-devices/how-to-use-transcribe-assist-on-the-galaxy-s24
