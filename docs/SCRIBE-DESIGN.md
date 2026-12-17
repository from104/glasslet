# Glasslet Scribe 설계

녹음 파일·동영상 전사와 끝없는 실시간 받아쓰기를 하는 앱. 로컬에서만 인식한다. 조사와 근거는 [TRANSCRIBE-RESEARCH.md](TRANSCRIBE-RESEARCH.md). 이 문서는 구현 직전 수준의 설계이고 코드 조각은 의사 코드다(Rust 문법을 빌렸고 그대로 컴파일되지 않는다). 작성 2026-12-17. 착수는 Clip(0.5.x) 뒤.

같은 날 Antigravity(agy) 적대적 검증을 거쳤다. 지적 24건을 소스(UNIM, transcribe-cpp 0.6.0, Glasslet)와 대조해 참인 것은 반영했고 결과는 19장에 둔다.

## 0. 정해진 것

| # | 항목 | 결정 | 출처 |
|---|---|---|---|
| D1 | 이름 | Glasslet Scribe. 실행 파일 `glasslet-scribe`, CLI `glasslet-cli scribe` | 기현님 2026-12-17 |
| D2 | 1차 플랫폼 | Linux, Windows 데스크톱. Android는 휴대폰 RTF 측정 뒤 2차 | 기현님(추천안) |
| D3 | 엔진 크레이트 | UNIM 저장소에 `unim-asr`로 분리. Glasslet은 커밋 고정 git 의존 | 2장, Claude 판단 |
| D4 | 실시간 결과 | 앱 창 안에만. 복사, Memo 보내기. 커서 입력은 UNIM 몫 | 기현님(추천안) |
| D5 | 원본 음성 저장 | 기본 끔. 켜면 opus로 저장하고 구간 다시 듣기 가능 | 기현님(추천안) |
| D6 | 결과 고치기 | 구간 단위로 글을 고친다. 시각은 그대로 | 기현님(추천안) |
| D7 | 여러 파일 | 대기열. 창을 닫으면 멈추고 다음 실행 때 이어서 | 기현님(추천안) |
| D8 | 동기화 | 설정 일부만 settings-sync. 기록은 로컬 | 기현님(추천안) |
| D9 | 창 | 기본 창 + 작은 항상 위 모드 | 기현님(추천안) |
| D10 | 입력 | 실시간 녹음, 음성 파일, 동영상 파일 | 기현님 2026-12-17 |
| D11 | 출력 | SRT, 절대 시각 txt, 순번 txt, 평문 txt | 기현님 2026-12-17 |
| D12 | 언어 | 주 언어 + 보조 언어 하나(선택) | 기현님 2026-12-17 |
| D13 | 엔진·모델 | UNIM처럼 고를 수 있게 | 기현님 2026-12-17 |
| D14 | 경고 | `unim-asr`도 경고 0, `#[allow]` 없음. 옮겨 오는 코드의 `#[allow]`는 원인을 고쳐 없앤다 | 스위트 규칙 적용 |

## 1. 구성

```
UNIM 저장소 (공개)
  unim-asr/                 엔진 크레이트(새로 분리). UNIM 설정·D-Bus·IME 의존 없음
  unim-voice/               unim-asr 위의 얇은 서비스(IME 상주). 지금 동작 그대로
  src/voice_models.rs       unim-asr::catalog 를 다시 내보내기만 한다

Glasslet 저장소
  crates/glasslet-scribe-core/        UI 없음. 기록·작업·내보내기·기준 시각·설정. 단위 테스트
      feature "engine"                unim-asr(transcribe, download, capture) 를 켠다
  crates/glasslet-scribe/             Slint 창 + 머리 없는 실행 모드(`--run`)
  crates/glasslet-cli/src/scribe.rs   CLI 하위 명령. core 를 engine 없이 쓴다
```

- 엔진(transcribe.cpp, ggml, 모델 로드)은 `glasslet-scribe` 실행 파일에만 링크한다. 공용 `glasslet-cli`에 넣으면 CLI 전체가 커지고 Windows `dynamic-backends`에서는 CLI까지 ggml DLL에 묶인다.
- 그래서 `glasslet-cli scribe file`·`listen`은 `glasslet-scribe --run file …`을 자식 프로세스로 띄우고 stdin·stdout·stderr·종료 코드를 그대로 잇는다. `export`·`history`·`queue`·`model list`는 엔진 없이 CLI 안에서 끝난다. `model download`는 받기만 하므로 CLI 안에서 한다(ureq, 엔진 불필요).
- 스위트 규칙 그대로: 로직은 core, 창은 표시만, 공용은 `glasslet-shell`·`glasslet-ui`.

## 2. 엔진 크레이트 위치 (D3)

UNIM 소스(2026-12-17, `unim-voice/src`)를 읽고 정했다.

| 사실 | 의미 |
|---|---|
| 엔진 계층(`engine/`, `vad.rs`, `audio.rs`, `postprocess.rs`)이 UNIM 코어에서 쓰는 것은 `config::{VoiceEngine, VoiceModel}`과 `voice_models`뿐 | 떼어 내기 쉽다. 형과 카탈로그를 새 크레이트로 옮기고 UNIM 코어가 다시 내보낸다 |
| `voice_models.rs`는 std + `dirs`만 쓴다 | 카탈로그는 무거운 의존 없이 둔다. 엔진 라이브러리는 feature로 |
| CER·RTF 실측, 지어낸 문장 목록, 모델 핀(커밋·sha256)이 UNIM에서 갱신된다 | 두 곳에 두면 한쪽이 낡는다 |
| `download.rs`는 `ExitCode`와 탭 구분 출력에 묶여 있다 | 핵심과 출력층을 나눈다 |
| VAD `split()`·`Segmenter`는 구간의 표본 위치를 돌려주지 않는다 | 타임스탬프에 필요. 분리 때 추가 |
| `SpeechEngine::recognize(pcm)`에 언어·취소·타임스탬프가 없다. 언어는 로드 때 정해진다 | 호출별 옵션과 결과 칸을 더한다 |

결정: UNIM 저장소에 `unim-asr`를 만든다. Glasslet에 두면 IME 쪽(UNIM)이 앱 스위트 저장소에 묶인다. UNIM 저장소는 공개라 Glasslet CI가 git 의존을 받을 수 있다(2026-12-17 확인).

### 2.1 `unim-asr` feature

| feature | 들어가는 것 | 쓰는 곳 |
|---|---|---|
| (기본, 없음) | 카탈로그 형, 언어 목록, VAD, 리샘플러, 후처리, 경로 규칙 | UNIM 코어, Glasslet core |
| `transcribe` | transcribe-cpp 엔진, LangId, 장치 고르기 | unim-voice, `glasslet-scribe` |
| `sherpa` | sherpa-onnx 엔진 | unim-voice만. Glasslet 1차는 끔(빌드 때 GitHub에서 정적 라이브러리를 받아 오프라인 Flatpak 빌드와 맞지 않음) |
| `download` | ureq·rustls·sha2 받기 | unim-voice, Glasslet core·CLI |
| `capture` | 녹음 프로그램 자식 프로세스(Linux), WASAPI(Windows) | unim-voice, `glasslet-scribe` |
| `vulkan`, `dynamic-backends` | transcribe-cpp로 넘김 | 패키지 빌드 |

### 2.2 `unim-asr` API

```rust
// ---- 형 ----
pub const SAMPLE_RATE: u32 = 16_000;      // 엔진 입력은 언제나 16 kHz mono f32

pub enum EngineId { TranscribeCpp, SherpaOnnx }
// 설정 문자열은 UNIM 과 같다: "transcribe-cpp", "sherpa-onnx" (unim config.rs 의 as_str)

pub enum Device { Auto, Gpu, Cpu }
// Auto: 별도 그래픽카드가 있을 때만 GPU. 내장 그래픽만 있으면 CPU (UHD 630 에서 Vulkan 이 2배 느렸다).
// 지금 unim-voice main.rs 의 decide_backend 를 이 크레이트로 옮긴다
pub fn decide_device(d: Device) -> ResolvedDevice;

pub struct Lang(&'static str);            // ISO 639-1. "ko", "en", ...

pub struct CatalogEntry {
    /* 지금 voice_models::CatalogEntry 의 칸 그대로:
       id, engine, title, repo, commit, file, size, sha256, license, page_url,
       fit, notice, auto_gpu, auto_cpu, extra_files, subdir, max_secs */
    languages: &'static [Lang],           // 새: 지원 언어. 한 언어 모델은 [ko]
    kind: ModelKind,                      // 새
}
pub enum ModelKind { Asr, LangId }

pub struct Catalog { entries: Vec<CatalogEntry> }
impl Catalog {
    pub fn builtin() -> Catalog;                                  // UNIM 이 관리
    pub fn with(self, extra: &[CatalogEntry]) -> Catalog;         // 앱이 더하는 항목
    pub fn find(&self, id: &str) -> Option<&CatalogEntry>;
}

// ---- 모델 위치 ----
pub struct ModelDirs {
    pub own: PathBuf,              // 받고 지우는 곳 (앱마다)
    pub read_only: Vec<PathBuf>,   // 찾기만 하는 곳
}
impl ModelDirs {
    pub fn locate(&self, e: &CatalogEntry) -> Option<Located>;   // own 먼저. 크기만 확인(sha256 은 받을 때 한 번)
    pub fn local_models(&self) -> Vec<LocalModel>;               // "local:<파일>"
}
pub struct Located { pub dir: PathBuf, pub writable: bool }   // writable=false 면 지우기 금지
pub fn unim_model_dirs() -> Vec<PathBuf>;
// UNIM 이 찾는 곳 전부: Linux ~/.local/share/unim/models, /usr/share/unim/models,
// Windows %LOCALAPPDATA%\unim\models, unim-voice.exe 옆 models\ (지금 model_path.rs 규칙 그대로)

// ---- 엔진 ----
pub struct RecognizeOptions<'a> {
    pub lang: Option<Lang>,            // None: load 때 준 기본
    pub cancel: Option<&'a CancelToken>,   // transcribe-cpp CancelToken (cohere_v2 는 실행 중 취소를 지원)
    pub timestamps: Timestamps,        // None | Segment | Word
}
pub enum Timestamps { None, Segment, Word }

pub struct Recognized {
    pub text: String,
    pub words: Vec<Word>,              // timestamps=Word 일 때. 시각은 입력 pcm 처음부터 ms
    pub compute_ms: f32,
    pub partial: bool,                 // 출력이 잘리거나 반복으로 멈춰 일부만 나온 경우 true
}
pub struct Word { pub text: String, pub t0_ms: u32, pub t1_ms: u32 }

pub enum AsrError {
    // 구간 하나만 실패. 작업은 계속한다
    Segment(SegmentError),             // OutputTruncated, OutputRepetition (partial 글이 있으면 Recognized 로 돌려준다),
                                       // InputTooShort, 그 밖의 run 실패
    Cancelled,
    // 엔진 자체가 망가짐. 작업을 멈춘다
    Fatal(String),                     // 로드 실패, 장치 상실, 메모리 부족
}

pub trait SpeechEngine: Send {
    fn recognize(&mut self, pcm: &[f32], o: &RecognizeOptions) -> Result<Recognized, AsrError>;
    fn backend_name(&self) -> String;
    fn languages(&self) -> &[Lang];
    fn max_input_secs(&self) -> Option<f32>;     // 카탈로그 max_secs (예: Qwen 29.5)
}

pub struct LoadSpec<'a> {
    pub engine: EngineId,              // 경로로 추측하지 않는다 (지금 plan_for 의 추측은 unim-voice 에 남긴다)
    pub main_file: &'a Path,
    pub device: Device,
    pub default_lang: Lang,
}
pub fn load(spec: &LoadSpec) -> Result<Box<dyn SpeechEngine>, AsrError>;   // 0.5초 무음 예열까지

// ---- 언어 판별 (transcribe-cpp LangIdSession) ----
pub struct LangId { /* session */ }
impl LangId {
    pub fn load(path: &Path, device: Device) -> Result<LangId, AsrError>;
    pub fn min_secs(&self) -> f32;                                  // 모델의 min_audio_ms
    /// allowed 안에서 가장 그럴듯한 언어와 점수. allowed 가 1개면 판별 없이 그대로.
    /// pcm 이 min_secs 보다 짧으면 Err(Segment(InputTooShort))
    pub fn pick(&mut self, pcm: &[f32], allowed: &[Lang]) -> Result<(Lang, f32), AsrError>;
}

// ---- VAD ----
pub struct Span { pub start: u64, pub end: u64 }      // 표본 번호(16 kHz), 원본 처음부터
pub enum Cut { Pause, Forced }                         // 쉼으로 끊김 / 상한으로 잘림
pub enum VadEvent { Segment { span: Span, cut: Cut, pcm: Vec<f32> }, IdleTimeout }
pub struct VadConfig { pause_secs: f32, idle_secs: Option<f32>, max_segment_secs: f32 }  // idle None = 끄지 않음
pub struct Segmenter { /* 지금 구조 + origin + 누적 표본 수 */ }
impl Segmenter {
    pub fn new(cfg: VadConfig, origin: u64) -> Segmenter;   // origin: 첫 표본의 원본 표본 번호
    /// 이어서 하기용: 잡음 바닥만 배우고 구간은 내지 않는다. in_speech 이면 말하는 중 상태로 시작
    pub fn prime(&mut self, pcm: &[f32], in_speech: bool);
    pub fn push(&mut self, s: &[f32]) -> Vec<VadEvent>;
    pub fn finish(&mut self) -> Option<VadEvent>;
}

// ---- 리샘플 ----
pub struct Resampler { /* rubato FFT 또는 sinc */ }
impl Resampler {
    pub fn new(src_rate: u32, channels: u16) -> Resampler;   // 다운믹스(평균) + 16 kHz
    pub fn push(&mut self, interleaved: &[f32]) -> Vec<f32>;
    pub fn finish(&mut self) -> Vec<f32>;
}

// ---- 후처리 ----
pub fn clean(text: &str) -> String;
pub enum HallucinationRules { Dictation, Transcript }
// Dictation: 지금 UNIM 목록 그대로 ("감사합니다" 단독도 버림)
// Transcript: 방송 자막 흔적만 버림. "감사합니다" 단독은 실제 발화일 수 있어 남긴다
pub fn is_hallucination(text: &str, r: HallucinationRules) -> bool;
pub fn suspicion(text: &str, lang: Lang) -> Option<&'static str>;
// 지금 suspicion 은 0x024F 위의 한글 아닌 글자를 모두 의심한다 → 일본어·중국어 구간이 전부 걸린다.
// 언어별 허용 문자 범위로 바꾼다 (ko: 한글+라틴, ja: 가나+한자+라틴, zh: 한자+라틴, ...)

// ---- 받기 ----
pub enum DlEvent { Start { total: u64, resume_from: u64 }, Progress { got: u64, total: u64 }, Verify, Done(PathBuf) }
pub enum DlError { UnknownModel, Busy, NoSpace, Network(String), Http(u16), Checksum, Io(String), Cancelled }
pub fn download(e: &CatalogEntry, dir: &Path, cancel: &AtomicBool, on: &mut dyn FnMut(DlEvent)) -> Result<PathBuf, DlError>;
// cancel 은 읽기 사이마다 본다. 읽기 시간 제한을 5초로 두어 취소가 늦지 않게 한다(지금 60초).
// unim-voice 의 --download-model 탭 줄 출력은 on 콜백을 찍는 얇은 층으로 unim-voice 에 남는다

// ---- 마이크 (feature capture) ----
pub struct MicInfo { pub id: String, pub name: String }
pub fn list_mics() -> Result<Vec<MicInfo>, AsrError>;
// Linux 는 새로 만든다: pw-dump 또는 pactl list sources short 를 읽는다
pub enum MicEvent<'a> { Audio(&'a [f32]), Lost(String) }
pub fn open_mic(id: Option<&str>, sink: Box<dyn FnMut(MicEvent) + Send>) -> Result<Mic, AsrError>;
// Linux: pw-record → parecord → arecord 순으로 띄우고 첫 0.5초 안에 죽거나 소리가 안 오면 다음 프로그램.
// (지금 capture.rs 는 PATH 의 첫 프로그램만 쓰고 실패해도 넘어가지 않는다)
impl Drop for Mic { /* 자식 프로세스 종료 또는 WASAPI 정지 */ }
```

### 2.3 UNIM 쪽 작업 목록

1. `unim-asr` 크레이트 생성, 2.2 형으로 옮기기. 기존 테스트 함께 이동.
2. 옮기는 코드의 `#[allow]`(지금 `download.rs` 1곳)는 원인을 고쳐 없앤다(D14). `unim-voice`에 남는 `#[allow]`(main.rs, wire.rs)는 UNIM 규칙에 따른다.
3. `VoiceEngine`·`VoiceModel`·`voice_models`는 UNIM 코어에서 `unim-asr`를 다시 내보낸다. 설정 파일 값은 바뀌지 않는다.
4. `Segmenter`: origin, 누적 표본 수, `Span`, `Cut`, `prime()`. `idle_secs`를 `Option`으로.
5. `RecognizeOptions`: `RunOptions.language`·`CancelToken`·타임스탬프 종류를 호출마다 채운다. 결과의 구간·단어 시각을 `Word`로 옮긴다.
6. `AsrError` 분류. transcribe-cpp `OutputTruncated`·`OutputRepetition`의 partial 글을 살린다.
7. `download()`와 `run_cli()` 분리, 읽기 시간 제한 5초.
8. `LangId` 래퍼와 카탈로그 LangId GGUF 항목(크기·sha256은 받기 전 Hugging Face API로 확인).
9. `Resampler`, `decide_device`, `list_mics`(Linux), 녹음 프로그램 넘김, `suspicion` 언어별, `HallucinationRules`.
- UNIM 실세션의 음성 서비스·IME 서버를 시험 삼아 띄우지 않는다. 시험은 `cargo test`와 파일 입력으로만.
- 이 작업은 UNIM 쪽 스레드에서 한다(agent-plaza로 전달).

## 3. 데이터

### 3.1 폴더

기록과 모델은 이 PC에만 둔다(D8). Windows `%APPDATA%`(로밍)에 두면 회사 PC에서 GB 단위 모델과 기록이 로밍 프로필로 올라간다. 그래서 `glasslet-shell`에 `paths::local_data_root()`를 새로 둔다: Linux `~/.local/share/glasslet`(= `data_root`), Windows `%LOCALAPPDATA%\glasslet\data`, `GLASSLET_DATA_DIR`가 있으면 그것.

```
<local_data>/scribe/
  records/<id>/meta.json          기록 머리 (3.2). 작을 때만 통째로 다시 쓴다
  records/<id>/segments.jsonl     구간. 덧붙이기만 (3.3)
  records/<id>/audio.opus         원본 녹음 (D5 켰을 때만)
  records/<id>/spill/             실시간 인식이 밀릴 때 잠깐 쓰는 음성 (4.5). 인식하면 바로 지움
  trash/<id>/                     지운 기록 (10.1). 30일 뒤 지움
  queue.json                      대기열 (7장)
  models/                         Scribe 가 받은 모델 (ModelDirs.own)
  .lock                           records·queue 를 고치는 프로세스 간 잠금 (DirLock)
<config>/scribe/settings.json     설정 (9장)
```

- `<id>`: `glasslet_shell::id`(시각 기반, 정렬 가능).
- 권한(Unix): `scribe/` 아래 폴더는 만들 때 0700, 파일은 열 때 0600(`OpenOptions::mode`). `write_atomic` 파일과 opus·spill·jsonl 모두 이 함수로 연다(`scribe_core::fs::create_private`).
- `meta.json`은 `write_atomic`(임시 파일 → fsync → rename). `segments.jsonl`은 덧붙이고 구간마다 `fdatasync`.

### 3.2 `meta.json`

```json
{
  "v": 1,
  "id": "01JF8...",
  "kind": "file",                       // "file" | "live"
  "title": "회의 녹음 2026-12-17",
  "source": {                           // live 면 null
    "path": "/home/.../rec.m4a",
    "size": 12345678,
    "mtime": "2026-12-17T10:50:00Z",
    "track": 0,
    "rate": 48000,
    "duration_s": 3605.120
  },
  "base_time": {
    "at": "2026-12-17T19:46:05+09:00",  // RFC 3339, 오프셋 포함
    "source": "metadata",               // recording | metadata | filename | mtime | manual | none
    "note": "mp4 creation_time"
  },
  "clock": [[0, "2026-12-17T19:46:05.120+09:00"], [960000, "2026-12-17T19:47:05.131+09:00"]],
                                        // live 만: (표본 번호, 벽시계) 기준점, 60초마다 (4.5)
  "engine": { "engine": "transcribe-cpp", "model": "cohere-transcribe-2.0-nano", "device": "cpu" },
  "lang": { "primary": "ko", "secondary": "en" },
  "status": "done",                     // queued | running | paused | done | failed | cancelled | interrupted
  "progress": { "done_until": 57681920, "last_cut": "pause" },   // 표본 번호(u64). 이어서 하기용
  "error": null,                        // { "code": "needs-ffmpeg", "message": "..." }
  "stats": { "segments": 812, "gated": 40, "dropped": 3, "flagged": 12 },
  "audio": null,                        // "audio.opus" 면 다시 듣기 가능
  "created": "2026-12-17T19:46:05+09:00",
  "updated": "2026-12-17T20:47:11+09:00"
}
```

### 3.3 `segments.jsonl`

한 줄이 한 변경이다. 읽을 때 처음부터 적용한다.

```json
{"op":"add","i":1,"s0":196800,"s1":252800,"lang":"ko","text":"인식한 글","words":[["인식한",196800,212000],["글",214400,252800]],"flag":false}
{"op":"edit","i":1,"text":"고친 글"}
{"op":"revert","i":1}
{"op":"del","i":7}
```

- 시각은 표본 번호(16 kHz, u64). 초로 바꾸는 것은 내보낼 때(`s / 16000`). 부동소수점 누적 오차를 없앤다.
- `words`: 단어 시각(엔진이 줄 때). SRT 나누기(8.1)와 다시 듣기 위치에 쓴다.
- 원문은 `add`에 남고 `edit`는 덧씌운다. `revert`로 원문으로.
- 작업이 끝나면(`done`) 한 번 압축한다: 적용 결과만 남긴 새 파일로 `write_atomic`.
- 실시간에서 긴 기록도 쓰는 양이 구간 하나 크기로 일정하다. `meta.json`은 상태가 바뀔 때와 60초마다만 다시 쓴다.
- 버린 구간(소리 게이트, 지어낸 문장)은 쓰지 않는다. 개수만 `stats`.

### 3.4 고치는 주체는 하나

```
고치는 요청 (UI 편집, 이름 바꾸기, 기준 시각, CLI history/queue/retime)
   │
   ├─ 앱이 떠 있다 (instance::running) ─▶ instance::send(inbox, json 명령) ─▶ 앱의 기록 소유 스레드가 적용
   └─ 앱이 없다 ─▶ DirLock::acquire(scribe/.lock).keep_fresh() 아래에서 CLI 가 직접 적용
```

- 앱 안에서도 기록을 고치는 곳은 기록 소유 스레드(7장 worker) 하나다. UI는 명령만 보낸다. 그래서 작업 스레드의 주기 저장이 사용자 편집을 덮지 않는다.
- 작업 중인 기록의 편집은 `segments.jsonl`에 `edit` 줄로 덧붙인다. 작업 스레드도 같은 파일에 `add`만 덧붙이므로 순서만 지키면 충돌하지 않는다(같은 스레드가 쓴다).
- CLI `file`(별도 프로세스, `glasslet-scribe --run`)은 자기가 만든 새 기록만 쓴다. 다른 기록은 건드리지 않는다.

## 4. 입력

### 4.1 공통 흐름

```
source ─▶ decoder ─▶ Resampler(16k mono) ─▶ Segmenter(VAD) ─▶ [LangId] ─▶ SpeechEngine ─▶ postprocess ─▶ Segment
```

- 파일 전체를 메모리에 올리지 않는다(2시간이면 16 kHz f32로 약 460MB). 디코더가 패킷 단위로 흘려 보내고 VAD 버퍼(최대 구간 길이)만 쥔다.

### 4.2 디코더 선택

```rust
enum Decoder { Symphonia(..), Opus(..), Ffmpeg(Child) }

fn open_decoder(path: &Path, track: Option<usize>) -> Result<(Decoder, TrackInfo), InputError> {
    match symphonia::probe(path) {
        Ok(probe) => {
            let tracks = audio_tracks(&probe);            // 오디오 트랙만, 컨테이너 순서대로 0..
            if tracks.is_empty() { return Err(NoAudioTrack) }
            let t = pick_track(&tracks, track)?;
            match t.codec {
                c if symphonia_supports(c) => Ok(Symphonia::new(probe, t)),
                Codec::Opus                => Ok(Opus::new(probe, t)),      // 패킷은 symphonia, 디코딩은 libopus
                c => ffmpeg_or(c, path, t.ordinal),
            }
        }
        Err(_) => ffmpeg_or(Codec::Unknown, path, track.unwrap_or(0)),  // 컨테이너를 모르면 ffmpeg 에 맡긴다
    }
}

fn ffmpeg_or(c: Codec, path: &Path, ordinal: usize) -> Result<..> {
    match ffmpeg() { Some(ff) => Ok(Ffmpeg::spawn(ff, path, ordinal)), None => Err(NeedsFfmpeg(c)) }
}
// ffmpeg -nostdin -v error -i <path> -map 0:a:<ordinal> -ac 1 -ar 16000 -f f32le -
//   → 이미 16k mono. Resampler 를 거치지 않는다. 길이는 ffprobe 로 먼저 읽는다(없으면 진행률은 처리한 시간만)
fn ffmpeg() -> Option<PathBuf>;   // PATH 의 ffmpeg. Flatpak 은 KDE 6.10 런타임에 들어 있는 /usr/bin/ffmpeg
```

- symphonia가 푸는 것: wav, mp3, flac, Vorbis, AAC-LC, ALAC. 컨테이너: mp4/m4a/mov, mkv/webm, ogg.
- 못 푸는 것: Opus(→ libopus), HE-AAC·AC-3·E-AC-3·WMA 등(→ ffmpeg).
- 확인할 것(S1): symphonia가 mkv·webm·ogg·mp4 각각에서 Opus 패킷을 꺼내 주는지. 꺼내 주지 않으면 그 컨테이너의 Opus는 ffmpeg로.
- 트랙 순번은 "컨테이너 안 오디오 트랙 순서" 하나만 쓴다. ffmpeg `0:a:<n>`과 같은 순서인지 다중 트랙 표본으로 확인(S1).
- 트랙이 둘 이상이면 앱은 고르는 창을 띄운다(트랙 이름·언어·채널). CLI는 `--track` 없으면 0번을 쓰고 stderr에 알린다.
- stdin(`-`)은 시크할 수 없다. 0600 임시 파일로 받아 쓴 뒤 같은 경로로 처리하고 끝나면 지운다.

### 4.3 파일 작업과 이어서 하기

```rust
const PRIME: u64 = 3 * 16_000;     // 이어서 할 때 VAD 바닥을 배울 3초

fn run_file_job(job: &mut Job, eng: &mut Engines, cancel: &CancelToken, out: &mut dyn JobSink) -> Result<(), JobError> {
    check_source_unchanged(&job.meta)?;                          // 크기·수정 시각이 다르면 SourceChanged
    let (mut dec, info) = open_decoder(&job.meta.source.path, job.meta.source.track)?;
    let resume = job.meta.progress.done_until;                   // 표본 번호
    let from = resume.saturating_sub(PRIME);
    dec.seek_accurate(from)?;           // symphonia SeekMode::Accurate 후, 패킷 시각을 보고 from 직전 표본까지 버린다
    let mut rs = Resampler::new(info.rate, info.channels);
    let cfg = VadConfig { pause_secs: 0.6, idle_secs: None, max_segment_secs: eng.max_segment() };
    let mut vad = Segmenter::new(cfg, resume);

    // 1) 처음 3초: 바닥만 배운다. 앞 구간이 상한으로 잘렸으면(Forced) 말하는 중 상태로 시작
    let head = read_exact(&mut dec, &mut rs, resume - from)?;
    vad.prime(&head, job.meta.progress.last_cut == Cut::Forced);

    // 2) 본 처리
    while let Some(pcm) = dec.next().map(|p| rs.push(&p)).transpose()? {
        for ev in vad.push(&pcm) {
            let VadEvent::Segment { span, cut, pcm } = ev else { continue };
            match recognize_segment(eng, &job.meta.lang, span, &pcm, cancel) {
                Ok(Some(seg)) => out.add(seg),                  // segments.jsonl 에 덧붙임
                Ok(None) => {}
                Err(AsrError::Cancelled) => return pause(job),  // 이 구간은 없던 것으로. done_until 그대로
                Err(AsrError::Fatal(e)) => return Err(JobError::Engine(e)),
                Err(AsrError::Segment(_)) => unreachable!(),    // recognize_segment 가 흡수 (4.4)
            }
            job.meta.progress = Progress { done_until: span.end, last_cut: cut };
            out.progress(span.end, info.duration_samples);      // meta.json 은 60초마다만
        }
        if cancel.is_cancelled() { return pause(job) }
    }
    /* rs.finish(), vad.finish() 로 남은 구간 */
    done(job)
}
```

- 구간 경계는 VAD 구간 끝에서만 생긴다. `done_until`은 마지막으로 끝낸 구간의 끝이다. 다시 시작하면 정확히 그 표본부터 새 구간을 센다(`Segmenter::new(cfg, resume)`). 앞 3초는 바닥 학습에만 쓰고 구간으로 내지 않으므로 글이 겹치지 않는다.
- 앞 구간이 25초 상한으로 잘렸다면 말 한가운데서 다시 시작한다. 이때 `prime(.., in_speech=true)`로 말하는 중 상태로 시작해 첫 구간이 바로 이어진다. 잘린 자리의 낱말 하나가 둘로 갈릴 수 있다(이어서 하지 않을 때도 상한 자름에서 같은 일이 생긴다).
- 확인할 것(S1): 형식별 `seek_accurate` 정확도. 표본 단위로 맞지 않는 형식(일부 mp3 VBR)은 처음부터 디코딩하며 버리는 방식으로 대신한다(느리지만 정확).
- `max_segment()` = min(설정 `vad.max_segment_s`, 모델 `max_input_secs()`, 25). Qwen 계열(29.5초) 같은 모델 상한을 넘지 않는다.
- 파일 VAD 후보는 셋이다: UNIM 에너지 VAD, transcribe.cpp 내장 Silero VAD, cohere_v2 내장 장문 처리(35초 청커, 구간 시각을 돌려준다). 마지막 것은 한 번에 파일 전체를 넣어야 해서 이어서 하기·진행률이 어렵다. S2에서 같은 파일 10개로 CER·구간 수·처리 시간을 재서 고른다. 설계는 앞의 둘 중 하나로 짠다.

### 4.4 한 구간 인식

```rust
const LANGID_MIN_S: f32 = 1.5;       // 이보다 짧으면 판별하지 않는다. 측정 뒤 조정

fn recognize_segment(eng: &mut Engines, lang: &LangCfg, span: Span, pcm: &[f32], cancel: &CancelToken)
    -> Result<Option<Segment>, AsrError>
{
    if eng.gate.check(pcm) != Pass { eng.stats.gated += 1; return Ok(None) }

    let l = pick_lang(eng, lang, pcm);   // 아래
    let o = RecognizeOptions { lang: Some(l), cancel: Some(cancel), timestamps: eng.ts_kind() };
    let r = match eng.asr.recognize(pcm, &o) {
        Ok(r) => r,
        Err(AsrError::Segment(e)) => match e.partial() {
            Some(p) => p,                                     // 잘림·반복: 나온 데까지 쓰고 flag
            None => { eng.stats.failed += 1; log_kind(&e); return Ok(None) }   // 이 구간만 버림
        },
        Err(e) => return Err(e),                              // Cancelled, Fatal
    };
    let text = clean(&r.text);
    if text.is_empty() || is_hallucination(&text, HallucinationRules::Transcript) { eng.stats.dropped += 1; return Ok(None) }
    let flag = r.partial || suspicion(&text, l).is_some();
    Ok(Some(Segment { s0: span.start, s1: span.end, lang: l, text, words: offset(r.words, span.start), flag }))
}

fn pick_lang(eng: &mut Engines, lang: &LangCfg, pcm: &[f32]) -> Lang {
    let (Some(sec), Some(id)) = (lang.secondary, eng.langid.as_mut()) else { return lang.primary };
    if secs(pcm) < LANGID_MIN_S.max(id.min_secs()) { return eng.last_lang.unwrap_or(lang.primary) }
    match id.pick(pcm, &[lang.primary, sec]) {
        Ok((l, score)) if score >= eng.langid_threshold => { eng.last_lang = Some(l); l }
        _ => lang.primary,                                    // 점수 낮음·판별 실패: 주 언어
    }
}
```

- `flag` 구간은 화면에서 흐린 물결 밑줄, 툴팁 "인식이 불확실합니다". UNIM은 이런 구간을 버리지만 Scribe는 남긴다(긴 녹음에서 글이 사라지는 쪽이 더 나쁘다).
- 엔진 오류 중 `Fatal`만 작업을 멈춘다(7장). 구간 오류는 그 구간만 버리고 개수를 센다.
- 타임스탬프 종류: SRT를 내보낼 가능성이 있으면 `Word`, 아니면 `Segment`. 단어 시각은 RTF를 늘린다(vLLM 기준 Nano 20%, transcribe.cpp 값은 S2에서 측정). 측정 결과가 작으면 늘 `Word`로 둔다.
- 단어 시각은 양자화에 민감하다(GGUF 카드: Q8_0 이상 권장). Q4_K_M의 단어 시각 오차를 S2에서 잰다. 크면 자막용으로 Q8_0(528MB)을 카탈로그에 더하고 SRT 기본 사용자에게 권한다.

### 4.5 실시간 녹음

```
마이크 콜백 (WASAPI 0.2초 버퍼, 막으면 안 됨)
   │  ring.push(pcm)  ─ 잠금 없는 SPSC 고리 버퍼 (30초)
   ▼
오디오 스레드: ring.pop → [opus 인코딩 (D5)] → 음량 → Segmenter → seg_tx (bounded 8)
   │                                                    └ 가득 차면 spill/<i>.f32 로 (헤더: Span, Cut)
   ▼
인식 스레드: seg_rx → (spill 파일 우선, 오래된 것부터) → recognize_segment → segments.jsonl
```

```rust
fn start_live(rec: RecordId, eng: Arc<Mutex<Engines>>, ui: UiHandle) -> LiveHandle {
    let ring = Ring::<f32>::new(30 * 16_000);
    let stop = Arc::new(AtomicBool::new(false));
    let mic = open_mic(cfg.mic.as_deref(), Box::new(move |ev| match ev {
        MicEvent::Audio(pcm) => { ring.push_overwrite_oldest(pcm) }   // 오디오 스레드가 30초 넘게 멈추면 가장 오래된 소리를 잃는다. 그때 경고
        MicEvent::Lost(why) => { stop.store(true); ui.notify(MicLost(why)) }
    }))?;

    let audio = spawn(move || {
        let mut vad = Segmenter::new(VadConfig { pause_secs: cfg.pause, idle_secs: None, max_segment_secs: max_segment() }, 0);
        let mut opus = cfg.keep_audio.then(|| OpusWriter::create_private(dir.join("audio.opus")));
        let mut n: u64 = 0; let mut next_anchor = 0;
        while !stop.load() || !ring.is_empty() {
            let pcm = ring.pop_wait(100ms);
            if n >= next_anchor { meta.clock.push((n, now_local())); next_anchor += 60 * 16_000 }   // 벽시계 기준점
            n += pcm.len() as u64;
            if let Some(w) = opus.as_mut() { w.write(&pcm) }
            ui.level(rms(&pcm));
            for ev in vad.push(&pcm) { send_or_spill(&seg_tx, ev, &dir.join("spill")) }
        }
        if let Some(ev) = vad.finish() { send_or_spill(&seg_tx, ev, ..) }
        drop(seg_tx);                                  // 인식 스레드의 루프가 끝난다
    });

    let recog = spawn(move || {
        loop {
            let ev = next_spilled(&dir).or_else(|| seg_rx.recv().ok());   // 넘친 것 먼저(순서 유지)
            let Some(ev) = ev else { break };
            ui.pending(seg_rx.len() + spill_count(&dir));
            let r = recognize_segment(&mut eng.lock(), &lang, ev.span, &ev.pcm, &CancelToken::never());
            remove_spill_file_if_any(&ev);
            match r { Ok(Some(s)) => { out.add(s); ui.append(s) }, Ok(None) => {}, Err(Fatal(e)) => { ui.error(e); break }, _ => {} }
        }
        finish_record(rec);                           // status=done, 압축
    });
    LiveHandle { mic, stop, audio, recog }
}
// 정지: mic 를 drop(마이크 닫힘) → stop=true → 오디오 스레드가 남은 소리를 다 흘리고 seg_tx 를 닫음 → 인식 스레드가 다 처리하고 끝
```

- 콜백 안에서는 고리 버퍼에 복사만 한다. opus 인코딩, 파일 쓰기, VAD는 오디오 스레드에서.
- 인식이 밀려도 구간을 버리지 않는다. 대기 구간이 8개를 넘으면 spill 파일(0600)로 넘긴다. 녹음이 끝난 뒤 다 따라잡는다. spill은 인식하자마자 지운다. D5를 꺼도 인식 전까지는 음성이 디스크에 잠깐 남는다는 뜻이라 14장에 적는다.
- 절대 시각: `clock` 기준점(60초마다 표본 번호와 벽시계)으로 구간 시작의 벽시계를 보간한다. 절전·xrun으로 표본 수와 벽시계가 어긋나도 1분 안에서만 틀린다.
- 마이크가 사라지면(USB 뽑음) 녹음을 멈추고 지금까지를 저장, "마이크 연결이 끊어졌습니다" 알림.
- 실시간 중 파일 작업: 엔진은 하나다. 실시간이 우선이다. 파일 작업은 구간마다 엔진 잠금을 잡고 놓으므로 실시간 구간이 오면 그 사이에 끼어든다.
- 비정상 종료한 실시간 기록: 다음 실행 때 `interrupted`로 표시한다(파일 작업처럼 `queued`로 돌리지 않는다. 원본 파일이 없다). 남은 spill 파일이 있으면 그것만 인식해 붙이고 `done`.

## 5. 언어 (D12)

```rust
struct LangCfg { primary: Lang, secondary: Option<Lang> }

fn effective_lang(cfg: &LangCfg, model: &CatalogEntry, langid: Option<&Located>) -> Result<(LangCfg, Vec<Notice>), LangError> {
    let mut n = vec![];
    if model.languages.len() == 1 {                          // 한 언어 모델 (Zipformer Korean 등)
        n.push(Notice::LangLocked(model.languages[0]));
        return Ok((LangCfg { primary: model.languages[0], secondary: None }, n));
    }
    if !model.languages.contains(&cfg.primary) { return Err(UnsupportedLang(cfg.primary)) }
    let sec = cfg.secondary.filter(|s| model.languages.contains(s) && *s != cfg.primary);
    if sec.is_some() && langid.is_none() { n.push(Notice::NeedLangIdModel); return Ok((LangCfg { secondary: None, ..*cfg }, n)) }
    Ok((LangCfg { primary: cfg.primary, secondary: sec }, n))
}
```

- 보조 언어는 LangId 모델(VoxLingua107 ECAPA GGUF)이 있어야 켜진다. 없으면 설정에서 받기를 권하고 그동안 주 언어만 쓴다.
- 짧은 구간 규칙과 점수 문턱값은 4.4 `pick_lang`. 값은 S2 측정 뒤 정한다.
- 언어 코드 별칭: LangId 모델이 돌려주는 코드와 Cohere 언어 코드가 다를 수 있다(예: `zh` 대 `cmn`). `unim-asr`에 대응표를 둔다. 확인은 S2.
- 한 문장 안에서 섞인 말은 목표가 아니다(모델 한계, CS-FLEURS 21%).

## 6. 기준 시각 (절대 시각)

```rust
enum BaseSource { Recording, Metadata, Filename, Mtime, Manual, None }

fn auto_base_time(src: &SourceFile, tz: &Tz) -> (Option<DateTime<FixedOffset>>, BaseSource, String) {
    let meta = read_creation_time(&src.path);          // UTC 로 해석. 값이 없거나 이상하면 None (아래)
    let name = parse_filename_time(&src.path, tz);     // 로컬 시각으로 해석

    if let (Some(m), Some(f)) = (meta, name) {
        let diff = m - f;                              // 부호 있는 차
        if diff.abs() <= 2min { return (Some(m), Metadata, "컨테이너 생성 시각") }
        // 기기가 로컬 시각을 UTC 칸에 적은 경우: m = f(로컬 숫자) 을 UTC 로 읽은 값 → m - f = -(그날 tz 오프셋)
        let off = tz.offset_at(f);                     // 그 날짜의 오프셋 (+09:00, +05:30, 서머타임 포함)
        if (diff + off).abs() <= 2min { return (Some(f), Filename, "메타데이터 시각이 시간대만큼 어긋나 파일 이름 시각을 씀") }
        return (Some(m), Metadata, "메타데이터와 파일 이름 시각이 다름");   // 경고 표시
    }
    if let Some(m) = meta { return (Some(m), Metadata, "컨테이너 생성 시각") }
    if let Some(f) = name { return (Some(f), Filename, "파일 이름") }
    if let (Some(end), Some(d)) = (src.mtime, src.duration) { return (Some(end - d), Mtime, "수정 시각 − 길이 (신뢰도 낮음)") }
    (None, None, "")
}
```

- `read_creation_time`
  - mp4/mov `mvhd.creation_time`: 1904-01-01 기준 초. 0, 1970-01-01 근처(일부 기기가 1970 기준으로 잘못 씀), 미래 시각, 2000년 이전은 버린다.
  - mkv `Info/DateUTC`: 2001-01-01 기준 나노초.
  - wav `bext` `OriginationDate`+`OriginationTime`: 로컬로 해석.
  - ogg/flac `DATE`, mp3 ID3 `TDRC`: 시각까지 있을 때만.
  - symphonia가 내주지 않는 것은 작은 직접 파서(mp4 `moov/mvhd`, mkv `Info/DateUTC`).
- `parse_filename_time` 형식(앞에서부터 처음 맞는 것, 날짜만 있는 형식은 쓰지 않음):
  - `YYYYMMDD[_-T ]HHMMSS` (`20261217_194605`: 안드로이드 녹음기, 카메라)
  - `YYYY-MM-DD[ _T]HH[.:-]MM[.:-]SS` (`Recording 2026-12-17 19.46.05`: OBS, Windows 녹음기)
  - `YYMMDD_HHMMSS` (`261217_194605`: 일부 음성 녹음기)
  - 결과가 미래이거나 2000년 이전이면 버린다.
- 수정 시각은 보통 녹음이 끝난 시각이라 길이를 뺀다. 복사·메신저로 바뀌기 쉬워 가장 약하다. 이 값을 쓰면 결과 화면 머리에 노란 표시, CLI는 stderr 경고.
- 아무것도 없으면 `None`. 절대 시각 형식은 상대 시각(`[+00:01:02]`)으로 내보내고 화면에 "기준 시각을 정해 주십시오" 표시.
- 수동: 날짜·시각 입력. 이미 만든 기록도 언제든 바꾼다(구간은 표본 번호라 다시 인식하지 않는다).
- 실시간: `clock` 기준점(4.5).
- 표시 시간대: 설정 `time_display` = `system`(기본, 시스템 시간대로 바꿈) | `source`(기준 시각의 오프셋 그대로).

## 7. 작업과 스레드

```
UI 스레드 (Slint) ── 명령(채널) ──▶ 기록 소유 스레드(worker) ── 엔진 Mutex ── 실시간 스레드들(녹음 중)
                  ◀── 상태 스냅샷 (slint::invoke_from_event_loop)
instance inbox ──▶ (CLI·두 번째 실행의 명령도 같은 채널로)
```

```rust
enum Cmd {
    Enqueue(Vec<PathBuf>), Pause, Resume, CancelItem(RecordId), Retry(RecordId), Reorder(RecordId, usize),
    Edit { id: RecordId, i: u32, text: Option<String> }, Delete(Vec<RecordId>), Rename(RecordId, String),
    SetBaseTime(RecordId, BaseTime), Rerecognize(RecordId, EngineCfg),
    LiveStart, LiveStop, Quit,
}

fn worker_loop(rx: Receiver<Cmd>, q: &mut Queue, eng: &Arc<Mutex<Engines>>) {
    let cancel = CancelToken::new();
    loop {
        // 1) 명령을 먼저 처리 (편집 등은 기록 파일에 바로 덧붙임)
        while let Ok(c) = rx.try_recv() { apply(c, q, &cancel) }
        // 2) 다음 작업
        let Some(id) = q.next_runnable() else { apply(rx.recv(), q, &cancel); continue };
        let mut job = Job::open(id)?;
        set_status(&mut job, Running);
        let r = run_file_job(&mut job, &mut EngineGuard::per_segment(eng), &cancel, &mut sink(&rx, q));
        //               └ 구간마다 sink 가 rx 를 들여다봐 편집·취소 명령을 그 자리에서 처리한다
        match r {
            Ok(()) => {}
            Err(JobError::Input(e))   => fail(&mut job, e),            // 이 파일만 실패. 대기열은 계속
            Err(JobError::SourceChanged) => fail(&mut job, "원본 파일이 바뀌었습니다"),   // 처음부터 다시는 Retry 로
            Err(JobError::Engine(e))  => { fail(&mut job, e); q.pause(PauseReason::Engine) }
            Err(JobError::Disk(e))    => { pause_job(&mut job); q.pause(PauseReason::Disk) }
        }
    }
}
```

- 엔진은 처음 필요할 때 올리고(예열 포함), 마지막 사용 뒤 5분 지나면 내린다(Nano Q4_K_M 기준 메모리 수백 MB).
- 모델·장치·언어 설정을 바꾸면 다음 작업부터 적용한다. 한 기록 안에서 모델이 섞이지 않는다.
- 대기열 멈춤(엔진·디스크)은 UI에 띠로 보이고 "다시 시도"·"설정 열기" 버튼을 둔다(10.1). CLI는 `queue resume`.
- 창 닫기(D7): 취소 토큰으로 지금 구간을 끊고(cohere_v2는 실행 중 취소 지원) `paused`로 저장, 종료. 다음 실행 때 `paused`·`running`(비정상 종료) 파일 작업은 `queued`로 돌려 이어서 처리.
- 단일 인스턴스: `glasslet_shell::instance`. 두 번째 실행은 인자(파일 경로)를 inbox로 넘기고 끝난다.
- `glasslet-scribe --run file …`(CLI가 띄움)은 단일 인스턴스 잠금을 잡지 않는 별도 프로세스다. 새 기록 하나만 만들고 끝나면 앱이 떠 있을 때 inbox로 "목록 새로 읽기"를 보낸다. 메모리는 앱과 따로 든다(짧게 쓰고 끝나는 용도).

## 8. 내보내기 (D11)

```rust
enum Format { Srt, TxtTime, TxtNum, Txt, Json }
struct ExportOpts { join: Join, srt_crlf: bool, tz: TzChoice }

fn export(rec: &Record, f: Format, o: &ExportOpts) -> String {
    let segs: Vec<(&Segment, &str)> = rec.live_segments().map(|s| (s, s.current_text())).collect();   // del 빠짐, edit 반영
    let body = match f {
        Srt     => srt(&cues(rec, o), o.srt_crlf),
        TxtTime => segs.iter().map(|(s, t)| format!("[{}] {}", fmt_time(rec, s.s0, o.tz), t)).join("\n"),
        TxtNum  => segs.iter().enumerate().map(|(k, (_, t))| format!("{}. {}", k + 1, t)).join("\n"),
        Txt     => match o.join { Lines => segs.iter().map(|(_, t)| *t).join("\n"), Paragraph => join_paragraph(&segs) },
        Json    => segs.iter().map(|(s, t)| json_line(rec, s, t)).join("\n"),
    };
    body + "\n"
}

fn fmt_time(rec: &Record, s: u64, tz: TzChoice) -> String {
    match rec.wall_clock_at(s) {            // base_time + s/16000, live 면 clock 보간
        Some(t) => t.with_tz(tz).format("%Y-%m-%d %H:%M:%S"),   // 날짜를 늘 적는다
        None    => format!("+{}", hms(s)),  // 기준 시각 없음
    }
}
```

- 순번은 내보낼 때 1부터 다시 매긴다.
- `join_paragraph`: 구간 사이 공백 하나. 일본어·중국어 구간끼리는 공백 없이.
- 모든 파일 UTF-8, BOM 없음, LF. SRT만 `srt_crlf` 선택(오래된 재생기용).
- 빈 기록(구간 0개)은 빈 파일을 만들지 않고 오류로 끝낸다("내보낼 글이 없습니다").

### 8.1 SRT 나누기

```rust
const MAX_CUE_MS: u64 = 7_000;
const MIN_CUE_MS: u64 = 700;
fn max_line(lang: Lang) -> usize { match lang { ko | ja | zh => 16, _ => 42 } }   // 자막 관례(넷플릭스 한국어 16자, 영어 42자)
const MAX_LINES: usize = 2;

fn cues(rec: &Record, o: &ExportOpts) -> Vec<Cue> {
    let mut out = vec![];
    for s in rec.live_segments() {
        let t = s.current_text();
        if t.is_empty() { continue }
        let words = if s.edited() { None } else { s.words.as_ref() };   // 고친 글은 단어 시각과 맞지 않는다
        match words {
            Some(w) if !w.is_empty() => out.extend(pack_words(w, max_line(s.lang))),
            _ => out.extend(split_by_text(t, s.s0, s.s1, max_line(s.lang))),
        }
    }
    renumber(out)
}

// 단어 시각으로: 단어를 차례로 담다가 (a) 7초를 넘거나 (b) wrap 결과가 2줄을 넘거나 (c) 문장 끝 부호면 끊는다
fn pack_words(w: &[Word], line: usize) -> Vec<Cue> {
    let mut cues = vec![]; let mut cur: Vec<&Word> = vec![];
    for x in w {
        let next_text = join_words(&cur, x);
        let too_long = !cur.is_empty() && (x.s1 - cur[0].s0) * 1000 / 16_000 > MAX_CUE_MS;
        let too_wide = wrap(&next_text, line).len() > MAX_LINES;
        if too_long || too_wide { cues.push(cue(&cur, line)); cur.clear() }
        cur.push(x);
        if ends_sentence(&x.text) { cues.push(cue(&cur, line)); cur.clear() }
    }
    if !cur.is_empty() { cues.push(cue(&cur, line)) }
    cues
}

// 단어 시각이 없을 때 (고친 글, 단어 시각 없는 모델): 근사
fn split_by_text(t: &str, s0: u64, s1: u64, line: usize) -> Vec<Cue> {
    let dur_ms = (s1 - s0) * 1000 / 16_000;
    let n_by_time = ceil_div(dur_ms, MAX_CUE_MS).max(1);
    let pieces = split_text(t, line, MAX_LINES, n_by_time);   // 문장 부호 → 공백 → 글자 순으로 끊는다.
                                                              // 길이 조건과 개수(n_by_time 이상)를 모두 만족하게
    let total = pieces.iter().map(|p| weight(p)).sum::<u64>().max(1);   // weight = 공백 뺀 글자 수
    let mut acc = 0;
    pieces.iter().map(|p| {
        let a = s0 + (s1 - s0) * acc / total; acc += weight(p);
        let b = s0 + (s1 - s0) * acc / total;                 // 정수 산술. 마지막 큐의 끝 = s1
        Cue { s0: a, s1: b.max(a + MIN_CUE_MS * 16), lines: wrap(p, line, MAX_LINES) }
    }).collect()
}
// SRT 블록: "{n}\n{HH:MM:SS,mmm} --> {HH:MM:SS,mmm}\n{line1}\n[line2]\n\n"
```

- 줄 길이 판정과 실제 줄바꿈은 같은 `wrap()` 함수 하나로 한다.
- 큐 시각은 표본 번호 정수 산술로 계산한다. 이어지는 큐의 끝과 다음 시작이 겹치면 앞 큐 끝을 다음 시작으로 줄인다.

## 9. 설정

`<config>/scribe/settings.json`. settings-sync의 `Form::Prefs`로 등록하고 기기 고유 키는 `device` 목록(JSON 포인터)에 둔다.

```json
{
  "lang":   { "primary": "ko", "secondary": "" },
  "engine": { "engine": "auto", "model": "auto", "device": "auto" },
  "output": { "default_format": "txt-time", "join": "lines", "srt_crlf": false, "time_display": "system" },
  "live":   { "mic": "", "pause_s": 0.6, "keep_audio": false },
  "vad":    { "max_segment_s": 25 },
  "window": { }
}
```

```rust
const DEVICE_KEYS: &[&str] = &["/engine", "/live/mic", "/window"];   // 이 PC 만 (모델·GPU·마이크가 기기마다 다름)
settings_sync::register("scribe", Form::Prefs { device: DEVICE_KEYS });
```

- `model = "auto"`: UNIM 규칙과 같다. 장치가 GPU면 `auto_gpu` 순, CPU면 `auto_cpu` 순으로 설치된 첫 모델.
- 알 수 없는 값은 기본값으로 읽고 저장할 때 고친다.

## 10. 화면

스위트 UX 규칙(docs/UX-GUIDELINES.md, docs/UI-CHECKLIST.md)을 따른다. 아래는 Scribe에 고유한 것만.

### 10.1 기본 창

```
┌ 제목 줄: [● 녹음] [+ 파일]                       ⚙  ─ □ × ┐
│ (대기열 멈춤 띠: "인식 엔진 오류로 멈췄습니다 [다시 시도] [설정]") │
│ 기록 목록 (왼쪽)            │ 결과 (오른쪽)                       │
│  ▸ 회의 녹음 12-17  1:00:05 │ 머리: 기준 시각 · 출처 · 언어 · 모델  │
│  ▸ 실시간 12-17 19:46  ●    │ [2026-12-17 19:46:05] 첫 구간 글 …  │
│  ⏳ 강의.mp4  37%  ⏸ ✕      │ [2026-12-17 19:46:12] …             │
│                             │ 아래: 내보내기 ▾  복사  Memo로  🔍   │
└─────────────────────────────┴──────────────────────────────────────┘
```

- 좁은 창(600px 미만)에서는 목록과 결과를 한 칸씩, 결과 화면 왼쪽 위에 뒤로 화살표.
- 목록 항목: 제목, 날짜, 길이, 상태. 진행 중·대기 항목에는 일시 정지·취소 버튼, 실패 항목에는 다시 시도. 끌어서 순서 바꾸기.
- 결과 구간
  - 한 구간 = 한 줄 이상. 시각 표시는 보기 전환(절대 시각·순번·없음).
  - 두 번 누르기 또는 `Enter`: 고치기(D6). `Esc` 취소, `Enter` 저장. 고친 구간은 옆에 작은 점.
  - 오른쪽 클릭: 고치기, 원문으로 되돌리기, 이 구간 다시 듣기(오디오 있을 때), 여기부터 복사, 구간 지우기(되돌리기 토스트).
  - `flag` 구간: 흐린 물결 밑줄 + 툴팁.
  - 다시 듣기 중에는 그 구간에 재생 표시와 정지 버튼. 다른 구간을 누르거나 `Esc`면 멈춤.
- 끌어다 놓기: 창 어디든 파일을 놓으면 대기열에 넣는다(여러 개). 다중 트랙 파일은 트랙 고르기 대화상자.
- 기록 목록 오른쪽 클릭: 이름 바꾸기, 내보내기, Memo로 보내기, 기준 시각 바꾸기, 다시 인식(새 기록으로 만든다. 고친 글이 있는 원래 기록은 그대로 둔다), 휴지통으로.
- 지우기: 휴지통으로(`trash/`), 되돌리기 토스트. 휴지통 페이지에서 복원·완전 삭제(확인). 30일 뒤 자동 삭제.
- 다중 선택(Shift·Ctrl 클릭): 휴지통으로, 내보내기(폴더 하나에 각각).
- 검색(`/`): 모든 기록의 글에서 찾기. 결과를 누르면 그 기록의 그 구간으로 간다.

### 10.2 실시간 받아쓰기

- 녹음 버튼 또는 `R`: 새 기록을 만들고 바로 녹음. 다시 누르면 정지.
- 결과 아래에 "지금 말하는 중" 자리(음량 막대 하나). 인식이 끝난 구간은 그 자리에 바로 나타난다(결과는 바로, UI-CHECKLIST). 목록이 한 줄 늘어나는 자리 이동만 짧게 움직인다.
- 밀린 구간이 있으면 "인식 대기 3" 표시.
- 녹음 중에는 제목 줄의 녹음 점이 천천히 숨 쉰다(상태 표시용 빛). 움직임 줄이기 설정이면 멈춘 점.

### 10.3 작은 항상 위 모드 (D9)

- `M` 또는 제목 줄 버튼. 창이 가로로 긴 띠(기본 480×120)로 줄고 항상 위(Linux는 XWayland 경로).
- 내용: 최근 구간 2~3줄, 녹음 버튼, 원래 크기 버튼.
- 위치·크기는 기기 고유로 기억.

### 10.4 설정 (창 안 대화상자)

스위트 규칙대로 별도 창이 아니라 창 안 `ModalDialog`. 좁은 창에서는 덮는 페이지(뒤로 화살표).

| 칸 | 내용 |
|---|---|
| 언어 | 주 언어, 보조 언어("없음" 포함). 한 언어 모델이면 잠기고 이유 표시. 보조 언어에 LangId 모델이 없으면 "받기" |
| 인식 | 엔진, 모델, 연산 장치. "모델 관리" |
| 출력 | 기본 형식, 평문 이음, SRT CRLF, 시각 표시 |
| 실시간 | 마이크, 쉬는 시간, 원본 음성 저장 |
| 정보 | 버전, 라이선스, "Made with Slint", 모델 라이선스 고지 |

### 10.5 모델 관리

- 카탈로그 목록: 이름, 크기, 라이선스, 권장 장치, 지원 언어, 상태(받음 · UNIM 것 사용 중 · 없음).
- 받기: 동의(출처·라이선스·크기·고지 원문) → 진행 막대, 취소, 이어받기.
- 지우기: 자기 폴더 것만. UNIM 폴더 것은 "UNIM이 관리합니다"로 잠금.
- 첫 실행에 모델이 없으면 이 화면이 먼저 뜬다. 문구는 크기와 "한 번 받은 뒤에는 인식에 인터넷을 쓰지 않습니다".

### 10.6 키

한 글자 키 우선(스위트 접근성 규칙). 단 글 입력 칸에 초점이 있거나 IME 조합 중이면 한 글자 키를 앱 명령으로 가로채지 않는다(입력 칸으로 간다). 창의 winit 이벤트 훅에서 `glasslet_shell::window::OsModifiers::handle`을 부른다(고정 키).

| 키 | 동작 |
|---|---|
| `R` | 녹음 시작·정지 |
| `O` | 파일 열기 |
| `E` | 내보내기 메뉴 |
| `C` | 선택 구간(없으면 전체) 복사 |
| `N` | Memo로 보내기 |
| `T` | 시각 표시 전환 |
| `M` | 작은 모드 |
| `P` | 선택 구간 다시 듣기·정지 (`Space`는 초점 항목 누르기라 쓰지 않음) |
| `/` | 검색 |
| `Delete` | 선택 기록·구간을 휴지통으로 |
| `↑↓`, `Enter`, `Esc` | 이동, 고치기, 취소 |

- 팝업은 제목 줄 클릭·바깥 클릭·`Esc`로 닫힌다.
- 애니메이션: 목록 항목 추가·삭제, 진행 막대, 작은 모드 전환, 대화상자 열고 닫기. 인식 결과 글 자체는 바로 보인다.
- 접근성: 구간마다 이름(시각 + 글), 진행률 역할, 녹음 시작·정지와 대기열 멈춤을 알림으로. `tools/a11y/` 감사 통과.

## 11. CLI

`glasslet-cli scribe <명령>`. 스위트 CLI 규약(전역 `--json` → `{"v":1,"items":[…]}`, `--config-dir`, 종료 코드 0~4)을 따른다. 스위트 전역 옵션에 `--data-dir`를 더한다(지금 `--config-dir`는 data 루트로 전해지지 않는다. `GLASSLET_DATA_DIR`로 넘기도록 공용 `cli.rs`를 고친다).

```
scribe file <경로|-> [--format srt|txt-time|txt-num|txt|json] [-o <경로>]
                     [--base-time auto|<RFC3339>] [--require-base-time]
                     [--lang <코드>] [--lang2 <코드>|none] [--engine <id>] [--model <id>] [--device auto|gpu|cpu]
                     [--track <n>] [--join lines|paragraph] [--no-save] [--title <말>]
scribe tracks <경로>
scribe listen [--format …] [--mic <id>] [--pause <초>] [--stop-after-silence <초>] [--max <초>] [--keep-audio] [--no-save]
scribe mics
scribe export <기록 id> [--format …] [--base-time <RFC3339>] [-o <경로>]
scribe history list | show <id> | search <말> | trash <id>… | restore <id>… | to-memo <id> | retime <id> <RFC3339>
scribe model list | download <id> [--yes] | remove <id>
scribe engine list
scribe queue list | add <경로>… | pause | resume | cancel <id> | retry <id> | clear [--yes]
```

- `file`, `tracks`, `listen`, `mics`, `engine list`는 `glasslet-scribe --run <같은 인자>`를 띄워 잇는다(1장). `glasslet-scribe`가 없으면 종료 코드 1, "glasslet-scribe가 설치되어 있지 않습니다".
- 기록을 고치는 명령(`history trash|restore|retime`, `queue …`)은 3.4 규칙: 앱이 떠 있으면 inbox, 없으면 `DirLock` 아래에서 직접.
- 출력: 결과는 stdout, 진행·경고는 stderr. 진행 줄은 stderr가 터미널일 때만.
- `--json`
  - 한 번에 끝나는 명령: 스위트 규약 그대로.
  - `listen`, `file --format json`: 구간마다 한 줄(JSON Lines). 줄마다 `{"v":1,"i":…,"t0":…,"t1":…,"at":…,"lang":…,"text":…}`(`t0`·`t1`은 초, 소수 셋째 자리). 이 두 경우만 예외로 도움말에 적는다.
  - 오류 객체: 지금 스위트 형식 `{"error":…,"exitCode":…}`에 `"code"` 칸을 더한다(공용 `cli.rs`, 다른 앱에는 영향 없음, 없는 칸을 무시하는 파서는 그대로 동작). `code`: `no-model`, `needs-ffmpeg`, `unsupported-format`, `no-audio-track`, `no-mic`, `no-base-time`, `unsupported-lang`, `source-changed`, `engine`, `no-scribe`.
- 저장: 기본으로 기록에 남기고 끝에 stderr로 `id <기록 id>`(json이면 마지막 줄 `{"v":1,"id":…}`). `--no-save`면 남기지 않는다.
- 비대화형: 묻지 않는다.
  - `model download`는 `--yes`가 있어야 받는다(라이선스 동의). 고지 문구는 stderr에 먼저 찍는다. 없으면 종료 코드 3(스위트 의미: 안전 점검이 막음).
  - 기준 시각을 못 정하면 상대 시각으로 진행하고 stderr 경고. `--require-base-time`이면 종료 코드 1, `code=no-base-time`.
- 종료 코드: 0 성공, 1 실행·입출력 오류(모델 없음, 형식 미지원, ffmpeg 없음, 마이크 없음 포함. `code`로 구분), 2 사용법 오류(모르는 언어 코드 포함), 3 안전 점검이 막음(`--yes` 없음), 130 SIGINT(새 값. 스위트 도움말에 더한다).
- SIGINT: 지금 구간을 취소 토큰으로 끊고 그때까지의 결과를 내보낸 뒤 130. 저장하는 경우 기록은 `paused`로 남아 앱에서 이어서 할 수 있다.
- `listen --stop-after-silence <초>`: 그만큼 조용하면 끝(에이전트용). 기본은 끝나지 않음.

## 12. Memo 연동

```rust
fn to_memo(rec: &Record, fmt: Format) -> Result<Vec<MemoId>, Error> {
    let text = format!("# {}\n\n{}", rec.title, export(rec, fmt, &opts));
    let parts = split_under(text, MEMO_MAX_BYTES - 4096);   // Memo 한 장 상한 1 MiB (memo share.rs). 머리 여유
    parts.enumerate().map(|(k, p)| {
        let body = if parts.len() > 1 { format!("{p}\n\n({}/{})", k + 1, parts.len()) } else { p };
        memo_core::Store::create(&folder, &body, fallback, card)    // 지금 공개 API (store.rs)
    }).collect()
}
```

- 형식은 설정의 기본 형식. 메모는 일반 메모와 같다(Scribe 기록과 되돌려 연결하지 않음).
- 1 MiB를 넘으면 여러 장으로 나누고 "(1/3)"을 붙인다. 나누는 자리는 구간 경계.
- 앱이 떠 있는 Memo와 경쟁하지 않도록, Memo가 실행 중이면 Memo inbox 규약으로 보낸다(Memo 단일 인스턴스 방식). 착수 때 `glasslet-memo-core`의 외부 생성 경로를 Memo 쪽과 맞춘다.
- Memo Drive 동기화가 켜져 있으면 보낸 글은 Drive로 올라간다. 처음 보낼 때 한 번 알린다(14장).

## 13. 오류와 복구

| 상황 | 동작 |
|---|---|
| 처리 중 꺼짐 | `done_until`(표본 번호)부터 이어서. 저장된 구간은 다시 하지 않음 |
| 실시간 중 꺼짐 | `interrupted`. 남은 spill만 인식해 붙임 |
| 원본 파일이 사라짐 | 실패(`code=no-source`). 된 구간은 남김 |
| 원본 파일이 바뀜(크기·수정 시각) | 실패(`source-changed`). "처음부터 다시"는 사용자가 고름(앱 버튼, CLI `queue retry --restart`) |
| 구간 하나 인식 실패(잘림·반복·짧음) | 그 구간만: partial이 있으면 flag로 남기고 없으면 버리고 센다 |
| 엔진 오류(로드 실패, 장치 상실) | 그 작업 실패, 대기열 멈춤, 멈춤 띠 |
| GPU 오류 | CPU로 다시 올리고 계속, 한 번 알림 |
| 디스크 가득 | 대기열 멈춤. 녹음 중이면 녹음 정지, 이미 덧붙인 jsonl은 그대로 유효(마지막 줄이 깨졌으면 읽을 때 버림) |
| 기록 파일 손상 | `meta.json.bad-<시각>`으로 옮기고 목록에 "읽지 못한 기록". 지우지 않음 |

## 14. 보안과 개인정보

- 인식은 로컬에서만 한다. 네트워크는 모델 받기(Hugging Face, 커밋 고정 주소)에만 쓴다.
- 클라우드로 나가는 경로는 둘이고 둘 다 사용자가 켜야 한다: settings-sync(언어·출력 설정만, 기록·경로 없음), Memo로 보낸 글(Memo Drive 동기화가 켜져 있을 때. 처음 보낼 때 알림).
- 로그(`glasslet_shell::logfile`)에 전사문, 파일 이름, 경로를 남기지 않는다. 구간 수, RTF, 오류 종류만. 패닉 메시지에 글을 넣지 않는다.
- 파일 권한은 3.1. spill과 stdin 임시 파일도 0600이고 쓰자마자 지운다. D5를 꺼도 실시간 인식이 밀리는 동안 음성이 spill에 잠깐 남는다는 점을 설정의 "원본 음성 저장" 설명에 적는다.

## 15. 패키징과 크기

| 항목 | 방식 |
|---|---|
| transcribe.cpp | `glasslet-scribe`에만. Linux 정적 링크(CPU + Vulkan). Windows `dynamic-backends`(ISA별 CPU DLL + Vulkan DLL, UNIM과 같은 이유) |
| libopus | 정적 링크(BSD) |
| ffmpeg | 묶지 않음. deb/rpm `Suggests: ffmpeg`. Flatpak은 KDE 6.10 런타임의 `ffmpeg`를 쓴다(특허 코덱 범위는 S6에서 확인) |
| 마이크 | Linux는 녹음 프로그램 자식 프로세스. deb/rpm `Recommends: pipewire-bin | pulseaudio-utils`. Flatpak 런타임에는 `pw-record`·`parecord`가 있다. `--socket=pulseaudio`만으로 `pw-record`가 PipeWire에 붙는지는 미확인이라, 붙지 않으면 넘김(2.2)으로 `parecord`가 쓰인다 |
| 모델 | 묶지 않음. 첫 실행에 받기 |
| CLI | `glasslet-cli`에 엔진을 넣지 않는다(1장). Windows DLL은 `glasslet-scribe.exe` 옆에만 |
| 크기 | release 바이너리 증가분을 재서 기록(스위트 규칙) |

- Flatpak 파일 접근은 포털(파일 선택·끌어다 놓기). 대기열에 넣은 포털 경로가 다시 시작한 뒤에도 열리는지 S6에서 확인. 열리지 않으면 대기열에 넣을 때 문서 포털 영구 권한을 요청하거나, 실패 시 "파일을 다시 넣어 주십시오".
- UNIM 모델 폴더는 Flatpak에서 보이지 않으므로 건너뛴다.

## 16. 시험

| 대상 | 방법 |
|---|---|
| core 단위 | 기준 시각(파일명 형식 표, 메타데이터·파일명 충돌, +09:00·+05:30·서머타임, 1970·0·미래 값), 내보내기 4형식 골든 파일, SRT(단어 시각·근사 둘 다, 빈 글, 20초 짧은 글), 순번 재매김, edit/revert/del, jsonl 마지막 줄 깨짐, 스키마 옮기기 |
| 이어서 하기 | 같은 파일을 한 번에 / 구간마다 끊었다 다시 했을 때 구간 목록이 같은지(쉼 경계, 25초 상한 경계 둘 다) |
| 디코더 | 공개 FLEURS를 각 형식으로 변환한 묶음: wav, mp3(CBR·VBR), flac, ogg, opus, m4a(AAC-LC, HE-AAC), mp4, mkv(Opus), webm, mov, 다중 트랙 mkv. 표본 수·길이·seek 정확도 |
| 엔진 통합 | FLEURS ko 10문장 CER(UNIM 수치와 비교), 취소 지연, 구간 오류 흡수 |
| 동시성 | 작업 중 편집·이름 바꾸기·CLI retime이 사라지지 않는지, 앱 실행 중 CLI queue 명령 |
| 실시간 | 가짜 마이크(파일을 실시간 속도로 흘리는 명령, UNIM `UNIM_VOICE_CAPTURE_CMD` 방식). 인식을 일부러 늦춰 spill 경로. 실세션 마이크·IME는 쓰지 않음 |
| CLI | 종료 코드, stdout/stderr 분리, JSON Lines, SIGINT, `glasslet-scribe` 없을 때 |
| 화면 | `tools/iso/iso.sh` + headless sway, 라이트·다크, 좁은 창, 작은 모드, 한글 입력 칸에서 한 글자 키, a11y 감사 |
| 개인 녹음 | 숫자(CER·RTF)만 기록. 전사문 저장·커밋 금지 |
| 패키지 | deb, rpm, Flatpak, MSI를 설치해 파일 전사·녹음·모델 받기 확인(스위트 시험 규칙) |

## 17. 단계

| 단계 | 내용 | 끝 기준 |
|---|---|---|
| S0 | UNIM `unim-asr` 분리(2.3) | unim-voice 동작 그대로, UNIM 테스트 통과, 경고 0 |
| S1 | core: 디코더, 파일 작업·이어서 하기, 기록 저장, 내보내기 4형식, 기준 시각 | CLI `file`·`export`·`tracks`, 단위 테스트 |
| S2 | 측정 | i3-10100·gofu에서 Nano Q4_K_M RTF(구간·단어 시각 유무), 파일 VAD 셋 비교, LangId 크기·판별률·문턱값, Q4_K_M 단어 시각 오차 |
| S3 | 실시간, 대기열, CLI 나머지 | `listen`, `queue`, `history` |
| S4 | 창: 기본, 고치기, 설정, 모델 관리, 휴지통 | UI 체크리스트 통과 |
| S5 | 작은 모드, 다시 듣기, Memo 보내기, 보조 언어 | |
| S6 | 패키지 4종 설치 시험, 문서(README, CHANGELOG) | 스위트 릴리스에 포함 |

## 18. 열린 질문

| # | 질문 | 정하는 때 |
|---|---|---|
| Q1 | 파일 VAD: 에너지 / Silero / cohere_v2 장문 | S2 |
| Q2 | LangId 모델 크기, 짧은 구간 판별률, 점수 문턱값, 언어 코드 별칭 | S2 |
| Q3 | Q4_K_M 단어 시각 오차, 단어 시각의 RTF 비용 | S2 |
| Q4 | Flatpak에서 `pw-record`가 `--socket=pulseaudio`로 붙는지 | S3 |
| Q5 | symphonia 컨테이너별 Opus 패킷 추출, 메타데이터 시각 노출, 형식별 seek 정확도 | S1 |
| Q6 | Memo 외부 생성 경로(inbox) 규약 | S5 |
| Q7 | 다시 듣기 재생 라이브러리(cpal 등)와 크기 | S5 |
| Q8 | Flatpak 포털 경로의 재시작 뒤 유효성 | S6 |

## 19. 적대적 검증 기록 (2026-12-17)

agy(셸 금지)가 낸 지적을 gofu에서 소스와 대조했다. 참으로 판정해 고친 것:

| 심각도 | 지적 | 고친 곳 |
|---|---|---|
| 치명 | 기준 시각의 "정시간 차" 조건이 늘 참이라 메타데이터를 덮어씀 | 6장: 그날 tz 오프셋과 ±2분 비교 |
| 치명 | cohere_v2가 구간·단어 시각과 실행 중 취소를 지원하는데(transcribe-cpp 0.6.0 capabilities, CancelToken) 없다고 씀 | 2.2, 4.3, 4.4, 8.1 |
| 치명 | 이어서 하기: 시크 뒤 VAD 바닥이 말소리로 잡힘, 1초 되감기·상한 자름 경계에서 글이 겹치거나 빠짐 | 4.3: 표본 번호 진행, `prime()`, `Cut` |
| 높음 | 작업 스레드의 주기 저장이 사용자 편집을 덮음, CLI가 잠금 없이 queue를 고침 | 3.3, 3.4, 7장 |
| 높음 | TOML 설정은 settings-sync가 못 받음, Windows data_root가 로밍 폴더, `--config-dir`가 data로 안 감 | 3.1, 9장, 11장 |
| 높음 | 엔진을 공용 CLI에 링크하면 CLI가 커지고 Windows DLL에 묶임 | 1장, 15장 |
| 높음 | 구간 하나의 출력 잘림·반복·짧은 입력이 작업 전체를 실패시킴 | 2.2 `AsrError`, 4.4, 13장 |
| 높음 | 엔진 id `transcribe.cpp`가 UNIM 값 `transcribe-cpp`와 다름 | 2.2 |
| 높음 | `suspicion()`이 일본어·중국어를 모두 의심 | 2.2 언어별 |
| 높음 | 0600이 일부 파일에만, spill이 D5와 무관하게 음성을 남김 | 3.1, 14장 |
| 높음 | `OsModifiers::handle` 누락, 한 글자 키가 입력 칸·IME 조합과 충돌 | 10.6 |
| 높음 | 대기열 멈춤을 풀 UI 없음 | 7장, 10.1 |
| 중간 | 마이크 콜백 안 인코딩·파일 쓰기, 채널이 닫히지 않음, spill에 시각 없음 | 4.5 |
| 중간 | Memo API 모양과 1 MiB 상한 | 12장 |
| 중간 | 오류 JSON에 `code` 없음 | 11장 |
| 중간 | 영구 삭제가 휴지통 규칙 위반, 결과 글 등장 애니메이션이 "결과는 바로" 위반, 설정 별도 창이 대화상자 규칙과 다름, `Space` 충돌 | 10장 |
| 중간 | Linux `list_mics` 없음, 마이크 끊김 알림 불가, 녹음 프로그램 실패 시 넘어가지 않음 | 2.2 |
| 중간 | probe 실패 시 ffmpeg로 못 감, stdin 시크 불가, Auto가 내장 GPU 고름, 모델 `max_secs` 무시 | 4.2, 2.2, 4.3 |
| 중간 | 다중 트랙 고르기·다시 듣기 정지·다시 인식 때 고친 글 보호 없음 | 10.1 |
| 중간 | SRT: 7초 넘는 큐, 빈 글 0/0, 줄 판정과 줄바꿈 불일치, 한글 한 줄 40자, f32 누적 오차 | 8.1 |
| 낮음 | "모델 없음"을 종료 코드 3으로 둠 | 11장: 1 |
| (검증자 누락) | 끝없는 실시간에서 기록 전체를 5초마다 다시 씀 | 3.3 jsonl |
| (검증자 누락) | 비정상 종료한 실시간 기록이 파일 작업으로 다시 돌아감 | 4.5, 13장 |
| (검증자 누락) | 실시간 절대 시각이 절전·xrun에 어긋남 | 4.5 `clock` |
| (검증자 누락) | "동기화 안 함"과 settings-sync·Memo Drive 동기화의 모순 | 14장 |
| (검증자 누락) | UNIM 모델 경로 일부 누락 | 2.2 `unim_model_dirs` |

거짓으로 판정한 것: Flatpak 매니페스트에 `--device=dri` 없음(이미 있음), 런타임에 녹음 프로그램 없음(KDE 6.10에 있음), 숨 쉬는 녹음 점이 규칙 위반(상태 표시 빛은 허용, 움직임 줄이기에서는 멈춤), Wayland에서 항상 위 불가(스위트 기본 경로가 XWayland).

해소한 질문: UNIM 저장소는 공개(vendor 사본 불필요). Flatpak 런타임에 `pw-record`·`parecord`·`ffmpeg`가 있다(ffmpeg-full 확장의 실행 파일은 없어 런타임 것을 쓴다).

미확인으로 남긴 것: Windows `dynamic-backends` DLL이 CLI에서 실제로 실패하는지(설계를 바꿔 무관해짐), 포털 경로 유효성(Q8), ureq·TLS 의존 중복, `init_backends_default` 동시 호출, LangId 언어 코드 별칭(Q2), mvhd 1970 값 처리(6장에서 버리도록 함).
