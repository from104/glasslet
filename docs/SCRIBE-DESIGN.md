# Glasslet Scribe 설계

녹음 파일·동영상 전사와 끝없는 실시간 받아쓰기를 하는 앱. 로컬에서만 돈다. 조사와 근거는 [TRANSCRIBE-RESEARCH.md](TRANSCRIBE-RESEARCH.md). 이 문서는 구현 직전 수준의 설계이고, 코드 조각은 의사 코드다(Rust 문법을 빌렸지만 그대로 컴파일되지 않는다). 작성 2026-12-17. 착수는 Clip(0.5.x) 뒤.

## 0. 정해진 것

| # | 항목 | 결정 | 출처 |
|---|---|---|---|
| D1 | 이름 | Glasslet Scribe, 실행 파일 `glasslet-scribe`, CLI `glasslet-cli scribe` | 기현님 2026-12-17 |
| D2 | 1차 플랫폼 | Linux, Windows 데스크톱. Android는 휴대폰 RTF 측정 뒤 2차 | 기현님(추천안) |
| D3 | 엔진 크레이트 | UNIM 저장소에 `unim-asr`로 분리, Glasslet은 커밋 고정 git 의존 | 2장, Claude 판단 |
| D4 | 실시간 결과 | 앱 창 안에만. 복사, Memo 보내기. 커서 입력은 UNIM 몫 | 기현님(추천안) |
| D5 | 원본 음성 저장 | 기본 끔. 켜면 opus로 저장, 구간 다시 듣기 가능 | 기현님(추천안) |
| D6 | 결과 고치기 | 구간 단위로 글을 고친다. 시각은 유지 | 기현님(추천안) |
| D7 | 여러 파일 | 대기열. 창을 닫으면 멈추고 다음 실행 때 이어서 | 기현님(추천안) |
| D8 | 동기화 | 설정만 settings-sync. 기록은 로컬 | 기현님(추천안) |
| D9 | 창 | 기본 창 + 작은 항상 위 모드 | 기현님(추천안) |
| D10 | 입력 | 실시간 녹음, 음성 파일, 동영상 파일 | 기현님 2026-12-17 |
| D11 | 출력 | SRT, 절대 시각 txt, 순번 txt, 평문 txt | 기현님 2026-12-17 |
| D12 | 언어 | 주 언어 + 보조 언어 하나(선택) | 기현님 2026-12-17 |
| D13 | 엔진·모델 | UNIM처럼 고를 수 있게 | 기현님 2026-12-17 |

## 1. 구성

```
UNIM 저장소
  unim-asr/                 엔진 크레이트(새로 분리). UNIM 설정·D-Bus·IME 의존 없음
  unim-voice/               unim-asr 위의 얇은 서비스(IME 상주)
  src/voice_models.rs       unim-asr::catalog 를 다시 내보내기만 한다

Glasslet 저장소
  crates/glasslet-scribe-core/   UI 없음. 기록·작업·내보내기·기준 시각·설정. 단위 테스트
  crates/glasslet-scribe/        Slint 창. core 상태를 보이고 명령만 보낸다
  crates/glasslet-cli/src/scribe.rs   CLI 하위 명령. core 를 직접 부른다
```

- 스위트 규칙 그대로: 로직은 core, 창은 표시만, 공용은 `glasslet-shell`·`glasslet-ui`.
- `glasslet-scribe-core`만 `unim-asr`에 의존한다. CLI도 core를 통해서만 엔진을 쓴다.

## 2. 엔진 크레이트 위치 (D3)

UNIM 소스(2026-12-17, `unim-voice/src`)를 읽고 정했다.

| 사실 | 의미 |
|---|---|
| 엔진 계층(`engine/`, `vad.rs`, `audio.rs`, `postprocess.rs`)이 UNIM 코어를 쓰는 곳은 `config::{VoiceEngine, VoiceModel}`과 `voice_models` 뿐이다 | 떼어 내기 쉽다. 열거형과 카탈로그를 새 크레이트로 옮기고 UNIM 코어가 다시 내보내면 된다 |
| `voice_models.rs`는 std + `dirs`만 쓴다고 머리말에 적혀 있다 | 카탈로그는 무거운 의존 없이 둘 수 있다. IME 코어가 엔진 라이브러리를 끌어오지 않게 feature로 나눈다 |
| CER·RTF 실측, 지어낸 문장 목록, 모델 핀(커밋·sha256)이 UNIM에서 계속 갱신된다 | 두 곳에 두면 한쪽이 낡는다 |
| `download.rs`는 `ExitCode`와 탭 구분 출력에 묶여 있다 | 핵심(받기·검증·이어받기)과 CLI 출력층을 나눠야 한다. 어느 쪽에 두든 해야 할 일 |
| VAD `split()`과 `Segmenter`는 구간의 표본 위치를 돌려주지 않는다 | 타임스탬프에 꼭 필요. 분리 때 추가 |
| `SpeechEngine::recognize(pcm)`에 언어·취소가 없고, 언어는 로드 때 정해진다 | 호출별 옵션을 더한다 |

결정: UNIM 저장소에 `unim-asr`를 만든다. Glasslet에 새로 만들면(안 b) UNIM이 Glasslet을 의존하게 되는데, IME 쪽이 앱 스위트 저장소에 묶이는 방향은 맞지 않는다.

조건과 대비
- Glasslet은 공개 저장소라 CI가 `unim-asr`를 받을 수 있어야 한다. UNIM 저장소가 비공개면 Glasslet `vendor/unim-asr`에 커밋 고정 사본을 두고(이미 `vendor/winit`를 같은 방식으로 쓴다) 갱신 스크립트로만 바꾼다. 공개 여부는 착수 때 확인한다(이 세션에서는 확인하지 못함).
- `unim-asr`는 edition 2021, rust-version 1.82. Glasslet(1.88, 2024)에서 의존으로 쓰는 데 문제없다.
- git 의존의 경고는 Cargo가 가려 보이지 않지만, UNIM 쪽에서도 경고 0을 지킨다.

### 2.1 `unim-asr` feature

| feature | 들어가는 것 | 쓰는 곳 |
|---|---|---|
| (기본, 없음) | 카탈로그 형, 언어 목록, VAD, 리샘플러, 후처리, 경로 규칙 | UNIM 코어, Glasslet core |
| `transcribe` | transcribe-cpp 엔진, LangId | unim-voice, Glasslet core |
| `sherpa` | sherpa-onnx 엔진 | unim-voice만(Glasslet 1차 끔: 빌드 때 GitHub에서 정적 라이브러리를 받아 오프라인 Flatpak 빌드와 맞지 않음) |
| `download` | ureq·rustls·sha2 받기 | unim-voice, Glasslet core |
| `capture` | pw-record/parecord/arecord 자식 프로세스, WASAPI | unim-voice, Glasslet core(데스크톱) |
| `vulkan`, `dynamic-backends` | transcribe-cpp 쪽으로 그대로 넘김 | 패키지 빌드 |

### 2.2 `unim-asr` API

```rust
// ---- 형 ----
pub const SAMPLE_RATE: u32 = 16_000;            // 엔진 입력은 언제나 16 kHz mono f32

pub enum EngineId { TranscribeCpp, SherpaOnnx }   // 설정 문자열 "transcribe.cpp", "sherpa-onnx"
pub enum Device { Auto, Gpu, Cpu }                // Auto: 별도 그래픽카드가 있을 때만 GPU (UHD 630 실측)

pub struct Lang(&'static str);                    // ISO 639-1. "ko", "en", ...

pub struct CatalogEntry {                         // 지금 voice_models::CatalogEntry 에 두 칸을 더한다
    /* id, engine, title, repo, commit, file, size, sha256, license, page_url,
       fit, notice, auto_gpu, auto_cpu, extra_files, subdir, max_secs  (지금 그대로) */
    languages: &'static [Lang],                   // 새: 지원 언어. 한 언어 모델은 [ko]
    kind: ModelKind,                              // 새: Asr | LangId
}
pub enum ModelKind { Asr, LangId }

pub struct Catalog { entries: Vec<CatalogEntry> }
impl Catalog {
    pub fn builtin() -> Catalog;                         // UNIM 이 관리하는 목록
    pub fn with(mut self, extra: &[CatalogEntry]) -> Catalog;   // 앱이 더하는 항목 (자막용 Q8_0 등)
    pub fn find(&self, id: &str) -> Option<&CatalogEntry>;
}

// ---- 모델 위치 ----
pub struct ModelDirs {
    pub own: PathBuf,              // 받고 지우는 곳. 앱마다 다르다
    pub read_only: Vec<PathBuf>,   // 찾기만 하는 곳. Glasslet 은 UNIM 폴더를 여기 둔다
}
impl ModelDirs {
    pub fn locate(&self, e: &CatalogEntry) -> Option<Located>;  // own 먼저, 다음 read_only. 파일 크기만 확인(sha256 은 받을 때 한 번)
    pub fn local_models(&self) -> Vec<LocalModel>;              // "local:<파일>"
}
pub struct Located { pub dir: PathBuf, pub writable: bool }    // writable=false 면 지우기 금지

// ---- 엔진 ----
pub struct RecognizeOptions<'a> {
    pub lang: Option<Lang>,        // None: 모델 기본(한 언어 모델) 또는 load 때 준 기본
    pub cancel: &'a AtomicBool,    // 구간 하나 안에서는 끊지 못한다(라이브러리 한계). 다음 구간 전에 본다
}
pub struct Recognized { pub text: String, pub compute_ms: f32 }

pub trait SpeechEngine: Send {
    fn recognize(&mut self, pcm: &[f32], o: &RecognizeOptions) -> Result<Recognized, AsrError>;
    fn backend_name(&self) -> String;
    fn languages(&self) -> &[Lang];
}

pub struct LoadSpec<'a> {
    pub engine: EngineId,          // 경로로 추측하지 않는다 (지금 plan_for 의 추측은 unim-voice 쪽에 남긴다)
    pub main_file: &'a Path,
    pub device: Device,
    pub default_lang: Lang,
}
pub fn load(spec: &LoadSpec) -> Result<Box<dyn SpeechEngine>, AsrError>;   // 예열(0.5초 무음)까지

// ---- 언어 판별 (transcribe-cpp LangIdSession) ----
pub struct LangId { /* session */ }
impl LangId {
    pub fn load(path: &Path, device: Device) -> Result<LangId, AsrError>;
    /// allowed 안에서 가장 그럴듯한 언어와 점수. allowed 가 1개면 판별하지 않고 그대로 돌려준다
    pub fn pick(&mut self, pcm: &[f32], allowed: &[Lang]) -> Result<(Lang, f32), AsrError>;
}

// ---- VAD: 구간 위치를 돌려주게 바꾼다 ----
pub struct Span { pub start: u64, pub end: u64 }        // 표본 번호(16 kHz 기준, 입력 처음부터)
pub enum VadEvent { Segment { span: Span, pcm: Vec<f32> }, IdleTimeout }
pub struct VadConfig { pause_secs: f32, idle_secs: Option<f32>, max_segment_secs: f32 }  // idle None = 끄지 않음
pub struct Segmenter { /* 지금 구조 + 누적 표본 수 */ }
impl Segmenter {
    pub fn push(&mut self, s: &[f32]) -> Vec<VadEvent>;
    pub fn finish(&mut self) -> Option<VadEvent>;
}

// ---- 리샘플 ----
pub struct Resampler { /* rubato 또는 직접 구현한 polyphase */ }
impl Resampler {
    pub fn new(src_rate: u32, channels: u16) -> Resampler;     // 다운믹스(평균) + 16 kHz
    pub fn push(&mut self, interleaved: &[f32]) -> Vec<f32>;
    pub fn finish(&mut self) -> Vec<f32>;
}

// ---- 후처리 (지금 그대로 옮김) ----
pub fn clean(text: &str) -> String;
pub fn is_hallucination(text: &str) -> bool;
pub fn suspicion(text: &str) -> Option<&'static str>;

// ---- 받기: 핵심과 출력층 분리 ----
pub enum DlEvent { Start { total: u64, resume_from: u64 }, Progress { got: u64, total: u64 }, Verify, Done(PathBuf) }
pub enum DlError { UnknownModel, Busy, NoSpace, Network(String), Http(u16), Checksum, Io(String), Cancelled }
pub fn download(e: &CatalogEntry, dir: &Path, cancel: &AtomicBool, on: &mut dyn FnMut(DlEvent)) -> Result<PathBuf, DlError>;
// unim-voice 의 --download-model 탭 줄 출력은 on 콜백을 찍는 얇은 층으로 unim-voice 에 남는다

// ---- 마이크 (feature capture) ----
pub struct MicInfo { pub id: String, pub name: String }
pub fn list_mics() -> Result<Vec<MicInfo>, AsrError>;
pub fn open_mic(id: Option<&str>, sink: Box<dyn FnMut(&[f32]) + Send>) -> Result<Mic, AsrError>;  // 16 kHz mono f32 를 sink 로
impl Drop for Mic { /* 자식 프로세스 종료 또는 WASAPI 정지 */ }
```

### 2.3 UNIM 쪽 작업 목록

1. `unim-asr` 크레이트 생성, 위 형으로 옮기기. 기존 테스트 함께 이동.
2. `VoiceEngine`·`VoiceModel`·`voice_models`는 UNIM 코어에서 `unim-asr`를 다시 내보낸다. 설정 파일 값은 바뀌지 않는다.
3. `Segmenter`에 누적 표본 수, `Span` 추가. `idle_secs`를 `Option`으로.
4. `RecognizeOptions` 추가. `transcribe_cpp::Asr::run`에서 `RunOptions.language`를 호출마다 채운다.
5. `download.rs`를 `download()` + `run_cli()`(unim-voice에 남김)로 나누기.
6. `LangId` 래퍼, 카탈로그에 LangId GGUF 항목(크기·sha256은 받기 전 Hugging Face API로 확인).
7. `Resampler` 추가(UNIM은 마이크 캡처 단계에서 녹음 프로그램이 16 kHz로 주므로 지금은 쓰지 않는다).
- UNIM 실세션의 음성 서비스·IME 서버를 시험 삼아 띄우지 않는다. 시험은 `cargo test`와 파일 입력으로만.
- 이 작업은 UNIM 쪽 스레드에서 한다(agent-plaza로 전달).

## 3. 데이터

### 3.1 폴더

```
<data>/scribe/                       glasslet_shell::paths 의 데이터 폴더 아래
  records/<id>/record.json           기록 하나 (3.2)
  records/<id>/audio.opus            원본 녹음 (D5, 켰을 때만)
  records/<id>/.lock                 처리 중인 작업이 잡는 잠금
  queue.json                         대기열 (7장)
  models/                            Scribe 가 받은 모델 (ModelDirs.own)
<config>/scribe/config.toml          설정 (9장)
```

- `<id>`: 시각 기반 정렬 가능한 id(`glasslet_shell::id` 재사용).
- 파일 권한: Unix 0600(폴더 0700). 전사문은 민감할 수 있다.
- 쓰기는 모두 `임시 파일 → fsync → rename`. 중간에 꺼져도 앞 판이 남는다.
- 모델 읽기 전용 경로: Linux `~/.local/share/unim/models/`, Windows `%LOCALAPPDATA%\unim\models\`. Flatpak에서는 접근하지 못하므로 경로가 없으면 조용히 건너뛴다.

### 3.2 `record.json`

```json
{
  "v": 1,
  "id": "01JF8...",
  "kind": "file",                     // "file" | "live"
  "title": "회의 녹음 2026-12-17",
  "source": {
    "path": "/home/.../rec.m4a",      // live 면 null
    "size": 12345678,
    "mtime": "2026-12-17T10:50:00Z",
    "track": 0,
    "duration_s": 3605.120
  },
  "base_time": {
    "at": "2026-12-17T19:46:05+09:00",   // RFC 3339, 오프셋 포함
    "source": "metadata",                // recording | metadata | filename | mtime | manual
    "note": "mp4 creation_time"          // 화면 표시용 설명
  },
  "engine": { "engine": "transcribe.cpp", "model": "cohere-transcribe-2.0-nano", "device": "cpu" },
  "lang": { "primary": "ko", "secondary": "en" },
  "status": "done",                    // queued | running | paused | done | failed | cancelled
  "progress": { "done_until_s": 3605.120 },   // 이어서 하기용
  "error": null,
  "segments": [
    { "i": 1, "t0": 12.300, "t1": 15.800, "lang": "ko",
      "text": "인식한 글", "edited": null }    // 고친 글은 edited, 원문은 text 에 그대로
  ],
  "audio": null,                       // "audio.opus" 면 다시 듣기 가능
  "created": "2026-12-17T19:46:05+09:00",
  "updated": "2026-12-17T20:47:11+09:00"
}
```

- 시각 `t0`/`t1`: 원본 처음부터 초, 소수 셋째 자리. 표본 번호 ÷ 16000.
- `edited`가 있으면 모든 출력에 `edited`를 쓴다. 되돌리기는 `edited = null`.
- 버린 구간(소리 게이트, 지어낸 문장)은 저장하지 않는다. 개수만 `stats`에 둔다(로그에 글 내용 금지).
- 스키마가 바뀌면 `v`를 올리고 읽을 때 옮긴다.

## 4. 입력

### 4.1 공통 흐름

```
source ─▶ decoder ─▶ Resampler(16k mono) ─▶ Segmenter(VAD) ─▶ [LangId] ─▶ SpeechEngine ─▶ postprocess ─▶ Segment
```

- 파일 전체를 메모리에 올리지 않는다. 2시간이면 16 kHz f32로 약 460MB다. 디코더가 패킷 단위로 흘려 보내고 VAD 버퍼(최대 25초)만 쥔다.

### 4.2 디코더 선택

```rust
enum Decoder { Symphonia(..), Opus(..), Ffmpeg(Child) }

fn open_decoder(path: &Path, track: Option<usize>) -> Result<(Decoder, TrackInfo), InputError> {
    let probe = symphonia::probe(path);                 // 컨테이너만 연다
    let tracks = audio_tracks(&probe)?;                 // 오디오 트랙만, 앱 순번 0.. 을 매긴다
    if tracks.is_empty() { return Err(NoAudioTrack) }
    let t = match track { Some(n) => tracks.get(n).ok_or(BadTrack)?, None => &tracks[0] };
    match t.codec {
        c if symphonia_supports(c)     => Ok(Symphonia::new(probe, t)),
        Codec::Opus                    => Ok(Opus::new(probe, t)),        // libopus 로 패킷 디코딩
        _ if let Some(ff) = ffmpeg()   => Ok(Ffmpeg::spawn(ff, path, t.ordinal)),
        c                              => Err(NeedsFfmpeg(c)),
    }
}

fn ffmpeg() -> Option<PathBuf> {
    // PATH 의 ffmpeg. Flatpak 은 /usr/lib/extensions 의 ffmpeg-full 확장이 있으면 그 경로
}

// Ffmpeg: ffmpeg -nostdin -v error -i <path> -map 0:a:<ordinal> -ac 1 -ar 16000 -f f32le -
//         → 이미 16k mono 라 Resampler 를 거치지 않는다
```

- symphonia가 푸는 것: wav, mp3, flac, Vorbis, AAC-LC, ALAC. 컨테이너: mp4/m4a/mov, mkv/webm, ogg.
- 못 푸는 것: Opus(→ libopus), HE-AAC·AC-3·E-AC-3·WMA 등(→ ffmpeg).
- symphonia가 Opus 패킷을 컨테이너에서 꺼내 주는지(mkv·webm·ogg·mp4 각각) 착수 때 표본으로 확인한다. 꺼내 주지 않는 컨테이너는 ffmpeg로 넘긴다.
- 트랙 순번은 "앱이 센 오디오 트랙 순서" 하나만 쓴다. ffmpeg의 `0:a:<n>`과 같은 순서다(둘 다 컨테이너 순서). 착수 때 다중 트랙 표본으로 확인.
- 길이(`duration_s`)는 컨테이너 값. 없으면 디코딩을 마친 뒤 표본 수로 채운다. 그동안 진행률은 "처리한 시간"만 보인다.

### 4.3 파일 작업

```rust
fn run_file_job(rec: &mut Record, eng: &mut Engines, cancel: &AtomicBool, ui: &dyn Progress) -> Result<(), JobError> {
    let (mut dec, info) = open_decoder(&rec.source.path, rec.source.track)?;
    let skip_to = rec.progress.done_until_s;                  // 이어서 하기
    dec.seek(skip_to.saturating_sub(1.0))?;                   // 1초 앞에서 시작해 VAD 가 말머리를 잡게
    let mut rs = Resampler::new(info.rate, info.channels);
    let mut vad = Segmenter::new(VadConfig { pause_secs: 0.6, idle_secs: None, max_segment_secs: cfg.max_segment() });
    vad.set_origin(seconds_to_samples(dec.position()));       // Span 이 원본 기준 표본 번호가 되게

    while let Some(packet) = dec.next()? {
        if cancel.load() { rec.status = Paused; return save(rec) }
        for ev in vad.push(&rs.push(&packet)) {
            if let VadEvent::Segment { span, pcm } = ev {
                if samples_to_seconds(span.end) <= skip_to { continue }     // 이미 한 구간
                if let Some(seg) = recognize_segment(eng, &rec.lang, span, &pcm, cancel)? {
                    rec.push_segment(seg);
                }
                rec.progress.done_until_s = samples_to_seconds(span.end);
                ui.progress(rec.progress.done_until_s, info.duration_s);
                save_every(rec, Duration::from_secs(10));         // 10초마다 디스크에
            }
        }
    }
    /* rs.finish(), vad.finish() 로 남은 구간 처리 */
    rec.status = Done; save(rec)
}
```

- 파일용 VAD: UNIM 에너지 VAD를 쓴다(`idle_secs: None`). transcribe.cpp 내장 Silero VAD가 더 정확하면 바꾼다. 착수 첫 주에 같은 파일 10개로 CER과 구간 수를 비교해 고른다. cohere_v2 내장 35초 청커는 구간 시각을 돌려주지 않아 쓰지 않는다.
- `max_segment()`: 기본 25초. 출력 형식에 SRT가 기본으로 잡혀 있으면 10초(8.3).

### 4.4 한 구간 인식

```rust
fn recognize_segment(eng: &mut Engines, lang: &LangCfg, span: Span, pcm: &[f32], cancel: &AtomicBool)
    -> Result<Option<Segment>, AsrError>
{
    if eng.gate.check(pcm) != Pass { eng.stats.gated += 1; return Ok(None) }
    let l = match (lang.secondary, eng.langid.as_mut()) {
        (Some(sec), Some(id)) => id.pick(pcm, &[lang.primary, sec])?.0,
        _ => lang.primary,
    };
    let r = eng.asr.recognize(pcm, &RecognizeOptions { lang: Some(l), cancel })?;
    let text = clean(&r.text);
    if text.is_empty() || is_hallucination(&text) { eng.stats.dropped += 1; return Ok(None) }
    // suspicion(): UNIM 은 버리지만 Scribe 는 남기고 표시만 한다(긴 녹음에서 글이 사라지는 쪽이 더 나쁘다)
    let flag = suspicion(&text).is_some();
    Ok(Some(Segment { t0: s(span.start), t1: s(span.end), lang: l, text, edited: None, flag }))
}
```

- `flag`가 선 구간은 화면에서 흐린 밑줄. 저장 스키마에 `"flag": true`.
- `is_hallucination` 목록의 "감사합니다" 단독 버림은 UNIM용 규칙이다. 회의 녹음에서는 실제 발화일 수 있으므로 Scribe에서는 단독 "감사합니다"를 버리지 않는다. 목록을 규칙 집합으로 나눠 `unim-asr`에 두고 앱이 고른다(`HallucinationRules::{Dictation, Transcript}`).

### 4.5 실시간 녹음

```rust
fn run_live(rec: &mut Record, eng: Arc<Mutex<Engines>>, ui: &dyn LiveUi) {
    let (tx, rx) = bounded::<VadEvent>(64);
    let started = now_local();                                   // 기준 시각 (source=recording)
    rec.base_time = BaseTime { at: started, source: Recording, note: "녹음 시작" };
    let mut vad = Segmenter::new(VadConfig { pause_secs: cfg.pause, idle_secs: None, max_segment_secs: cfg.max_segment() });
    let mut opus = cfg.keep_audio.then(|| OpusWriter::create(rec.dir().join("audio.opus")));
    let mic = open_mic(cfg.mic.as_deref(), Box::new(move |pcm| {
        if let Some(w) = opus.as_mut() { w.write(pcm) }          // 원본 저장은 VAD 와 무관하게 전부
        ui.level(rms(pcm));                                       // 음량 막대
        for ev in vad.push(pcm) { if tx.try_send(ev).is_err() { /* 아래 */ } }
    }))?;

    // 인식 스레드: 구간을 차례로 처리. 뒤처지면 대기 구간 수를 화면에 보인다
    for ev in rx {
        let VadEvent::Segment { span, pcm } = ev else { continue };
        ui.pending(rx.len());
        if let Some(seg) = recognize_segment(&mut eng.lock(), &rec.lang, span, &pcm, &never())? {
            rec.push_segment(seg); ui.append(&seg); save_every(rec, 5s);
        }
    }
}
```

- 큐가 차면(64구간, 약 10분 분량 이상 밀림) 구간을 버리지 않는다. 마이크 콜백에서 막지 않도록 큐를 디스크(`records/<id>/pending/*.f32`)로 넘친다. RTF가 1을 넘는 PC에서 오래 쓰면 결국 녹음이 끝난 뒤에 다 따라잡는다.
- 정지: 마이크를 닫고 `vad.finish()`의 마지막 구간까지 인식한 뒤 `Done`.
- 실시간 중 파일 작업: 엔진 세션은 하나다. 실시간이 우선이고, 파일 작업은 구간 사이에서 엔진 잠금을 놓고 기다린다(7장).
- 마이크가 사라지면(USB 뽑음) 녹음을 멈추고 지금까지를 저장, "마이크 연결이 끊어졌습니다" 표시.

## 5. 언어 (D12)

```rust
struct LangCfg { primary: Lang, secondary: Option<Lang> }

fn effective_lang(cfg: &LangCfg, model: &CatalogEntry, langid: Option<&CatalogEntry>) -> (LangCfg, Vec<Notice>) {
    let mut n = vec![];
    if model.languages.len() == 1 {                          // 한 언어 모델 (Zipformer Korean 등)
        n.push(Notice::LangLocked(model.languages[0]));
        return (LangCfg { primary: model.languages[0], secondary: None }, n);
    }
    if !model.languages.contains(&cfg.primary) { return error(UnsupportedLang(cfg.primary)) }
    let sec = cfg.secondary.filter(|s| model.languages.contains(s) && *s != cfg.primary);
    if sec.is_some() && langid.is_none() { n.push(Notice::NeedLangIdModel); return (LangCfg { secondary: None, ..*cfg }, n) }
    (LangCfg { primary: cfg.primary, secondary: sec }, n)
}
```

- 보조 언어를 켜면 LangId 모델(VoxLingua107 ECAPA GGUF)이 필요하다. 없으면 설정에서 받기를 권하고, 그동안 주 언어만 쓴다.
- 짧은 구간(1.5초 미만)은 LangId가 불안정할 수 있다. 1.5초 미만은 바로 앞 구간의 언어를 이어 쓴다. 첫 구간이면 주 언어. 문턱값은 측정 뒤 정한다.
- LangId 점수가 낮으면(문턱값 측정 뒤 결정) 주 언어로 둔다.
- 한 문장 안에서 섞인 말은 목표가 아니다(모델 한계).

## 6. 기준 시각 (절대 시각)

```rust
enum BaseSource { Recording, Metadata, Filename, Mtime, Manual }

fn auto_base_time(src: &SourceFile, tz: Tz) -> Option<(DateTime<FixedOffset>, BaseSource, String)> {
    let meta = read_creation_time(&src.path);          // 4.2 의 probe 에서. UTC 로 해석
    let name = parse_filename_time(&src.path, tz);     // 로컬 시각으로 해석
    match (meta, name) {
        (Some(m), Some(f)) if (m - f).abs() > 5min => {
            // 시간대만큼 어긋나면(±30분 오차 안에서 정시간 차) 기기가 로컬 시각을 UTC 칸에 적은 것으로 본다
            if is_whole_hour_offset(m - f) { return Some((f, Filename, "메타데이터 시각이 시간대만큼 어긋나 파일 이름 시각을 씀")) }
            return Some((m, Metadata, "메타데이터와 파일 이름 시각이 다름"))   // 경고 표시
        }
        (Some(m), _) => return Some((m, Metadata, "컨테이너 생성 시각")),
        (None, Some(f)) => return Some((f, Filename, "파일 이름")),
        _ => {}
    }
    let end = src.mtime?;
    let d = src.duration_s?;
    Some((end - d, Mtime, "수정 시각 − 길이 (신뢰도 낮음)"))
}
```

- `read_creation_time`: mp4/mov `mvhd.creation_time`(1904년 기준 초, 0이면 없음으로), mkv `DateUTC`, ogg/flac `DATE` 태그(날짜만이면 쓰지 않음), wav `bext` `OriginationDate/Time`(로컬로 해석), mp3 ID3 `TDRC`(시각까지 있을 때만). symphonia 메타데이터로 나오지 않는 것은 작은 직접 파서로 읽는다(mp4 `moov/mvhd`, mkv `Info/DateUTC`).
- `parse_filename_time` 형식(정규식, 앞에서부터 처음 맞는 것):
  - `YYYYMMDD[_-T ]HHMMSS` (`20261217_194605`, 안드로이드 녹음기, 카메라)
  - `YYYY-MM-DD[ _T]HH[.:-]MM[.:-]SS` (`Recording 2026-12-17 19.46.05`, OBS, Windows 녹음기)
  - `YYMMDD_HHMMSS` (`261217_194605`, 일부 음성 녹음기)
  - 날짜만 있는 형식은 쓰지 않는다.
- 수정 시각 기준은 녹음 끝 시각 − 길이. 복사·메신저로 바뀌기 쉬워 가장 약하다. 이 값을 쓰면 결과 화면 머리에 노란 표시, CLI는 stderr 경고.
- 수동: 날짜·시각 입력. 이미 만든 기록도 언제든 바꿀 수 있다(구간은 상대 시각이라 다시 인식하지 않는다).
- 실시간: 녹음 시작 시각(`Recording`). 시스템 시계가 녹음 중 바뀌어도 기준은 시작 때 값으로 고정.
- 표시 시간대: 기준 시각의 오프셋 그대로. 내보낼 때 시스템 시간대로 바꾸는 선택지(설정 `time.display = "source" | "system"`, 기본 `system`).

## 7. 작업과 스레드

```
UI 스레드 (Slint)  ── 명령 ─▶  Worker 스레드 1개  ── 엔진 Mutex ──  Live 스레드(녹음 중일 때만)
                    ◀─ 상태 스냅샷 (slint::invoke_from_event_loop)
```

```rust
struct Queue { items: Vec<RecordId> }               // queue.json 에 저장, 순서 = 처리 순서

fn worker_loop(q: &Queue, eng: &Arc<Mutex<Engines>>, cancel: &AtomicBool) {
    loop {
        let Some(id) = q.next_runnable() else { wait_for_command(); continue };
        let mut rec = load_and_lock(id)?;            // .lock 을 flock. 못 잡으면 다른 프로세스(CLI)가 처리 중 → 건너뜀
        rec.status = Running; save(&rec);
        match run_file_job(&mut rec, &mut eng_lock_per_segment(eng), cancel, ui) {
            Ok(()) => {}
            Err(JobError::Input(e)) => { rec.status = Failed; rec.error = Some(e.to_string()) }
            Err(JobError::Engine(e)) => { rec.status = Failed; /* 엔진 오류는 다음 작업도 실패할 가능성 → 대기열 멈춤 */ q.pause() }
        }
        save(&rec); unlock(rec);
    }
}
```

- 엔진은 처음 필요할 때 올리고(예열 포함), 마지막 작업 뒤 5분 동안 쓰지 않으면 내린다(메모리 335MB+).
- 모델·장치·언어 설정을 바꾸면 다음 구간부터가 아니라 다음 작업부터 적용(한 기록 안에서 모델이 섞이지 않게).
- 창 닫기(D7): 진행 중인 구간을 마치고 `Paused`로 저장, 종료. 다음 실행 때 `Paused`와 `Running`(비정상 종료)을 `queued`로 돌려 이어서 처리.
- 단일 인스턴스: `glasslet_shell::instance`. 두 번째 실행은 인자(파일 경로)를 첫 실행에 넘기고 끝난다.
- CLI와 앱이 동시에: CLI `file`은 대기열을 거치지 않고 자기 프로세스에서 엔진을 올린다. 같은 기록을 동시에 만지지 않도록 기록 단위 `.lock`만 쓴다. 메모리는 두 배가 되지만 CLI는 짧게 쓰고 끝나는 경우가 대부분이다.

## 8. 내보내기 (D11)

```rust
enum Format { Srt, TxtTime, TxtNum, Txt, Json }
struct ExportOpts { join: Join, srt_crlf: bool, tz: TzChoice }    // Join::{Lines, Paragraph}

fn export(rec: &Record, f: Format, o: &ExportOpts) -> String {
    let segs = rec.segments.iter().map(|s| (s, s.edited.as_deref().unwrap_or(&s.text)));
    match f {
        Srt     => srt(split_for_subtitles(rec), o.srt_crlf),
        TxtTime => segs.map(|(s, t)| format!("[{}] {}", fmt_abs(rec.base_time.at + s.t0, o.tz), t)).join("\n"),
        TxtNum  => segs.enumerate().map(|(k, (_, t))| format!("{}. {}", k + 1, t)).join("\n"),
        Txt     => match o.join { Lines => segs.map(|(_, t)| t).join("\n"), Paragraph => join_paragraph(segs) },
        Json    => segs.map(|(s, t)| json!({"i":s.i,"t0":s.t0,"t1":s.t1,"at":abs(s.t0),"lang":s.lang,"text":t})).join("\n"),
    }
    + "\n"
}
```

- 절대 시각 형식: `YYYY-MM-DD HH:MM:SS`. 날짜를 늘 적는다(자정을 넘는 녹음).
- 순번은 내보낼 때 다시 매긴다(버린 구간·지운 구간 때문에 `i`가 비어 있을 수 있다).
- `join_paragraph`: 구간 사이 공백 하나. 한국어·영어 모두. 일본어·중국어는 공백 없이.
- 모든 파일 UTF-8, BOM 없음, LF. SRT만 `srt_crlf` 선택.

### 8.1 SRT 나누기

```rust
const MAX_CUE_S: f32 = 7.0;
const MAX_LINE: usize = 40;        // 한 줄 글자 수 (한글·영문 같이 셈, 표시 폭 아님)
const MAX_LINES: usize = 2;

fn split_for_subtitles(rec: &Record) -> Vec<Cue> {
    let mut out = vec![];
    for s in &rec.segments {
        let text = s.edited.as_deref().unwrap_or(&s.text);
        let pieces = if s.t1 - s.t0 <= MAX_CUE_S && fits(text, MAX_LINE * MAX_LINES) {
            vec![text]
        } else {
            split_text(text, |p| fits(p, MAX_LINE * MAX_LINES))   // 문장 부호(. ? ! 。 , ) → 공백 → 글자 수 순으로 끊는다
        };
        let total: usize = pieces.iter().map(|p| weight(p)).sum();   // weight = 공백 뺀 글자 수
        let mut t = s.t0;
        for p in pieces {
            let d = (s.t1 - s.t0) * weight(p) as f32 / total as f32; // 글자 수 비례 (근사)
            out.push(Cue { start: t, end: t + d, lines: wrap(p, MAX_LINE, MAX_LINES) });
            t += d;
        }
    }
    renumber(out)                                       // 1부터
}
// SRT 블록: "{n}\n{HH:MM:SS,mmm} --> {HH:MM:SS,mmm}\n{line1}\n[line2]\n\n"
```

- 실시간 녹음과 SRT 기본 사용자는 VAD 상한을 10초로 낮춰 나누기 전 구간부터 짧게 한다(설정 `vad.max_segment_s`).
- 글자 수 비례 시각은 근사치다. 정확한 자막은 2차(Q8_0 + 단어 타임스탬프).

## 9. 설정

`<config>/scribe/config.toml`. 동기화(D8)되는 것과 기기 고유를 나눈다.

```toml
[lang]                     # 동기화
primary = "ko"
secondary = ""             # "" = 없음

[engine]                   # 동기화하지 않음 (기기마다 모델·GPU 가 다름)
engine = "auto"            # auto | transcribe.cpp | sherpa-onnx
model = "auto"             # auto | 카탈로그 id | local:<파일>
device = "auto"            # auto | gpu | cpu

[output]                   # 동기화
default_format = "txt-time"   # srt | txt-time | txt-num | txt
join = "lines"             # lines | paragraph
srt_crlf = false
time_display = "system"    # system | source

[live]                     # mic 만 기기 고유
mic = ""                   # "" = 시스템 기본
pause_s = 0.6
keep_audio = false         # D5

[vad]
max_segment_s = 25

[window]                   # 기기 고유 (위치·항상 위·투명도는 스위트 규칙대로 로컬)
```

- `model = "auto"`: UNIM 규칙과 같다. GPU면 `auto_gpu` 순, CPU면 `auto_cpu` 순으로 설치된 첫 모델.
- 알 수 없는 값은 기본값으로 읽고 저장할 때 고친다(UNIM과 같은 규칙).

## 10. 화면

### 10.1 기본 창

```
┌ 제목 줄: [●녹음] [+파일]                         ⚙  ─ □ × ┐
│ 기록 목록 (왼쪽)          │ 결과 (오른쪽)                      │
│  ▸ 회의 녹음 12-17  1:00:05 │ 머리: 기준 시각 · 출처 표시 · 언어 · 모델 │
│  ▸ 실시간 12-17 19:46  ●  │ [19:46:05] 첫 구간 글 …             │
│  ⏳ 강의.mp4  37%         │ [19:46:12] …                        │
│                           │ 아래: 내보내기 ▾  복사  Memo로  🔍  │
└───────────────────────────┴─────────────────────────────────────┘
```

- 좁은 창(600px 미만)에서는 목록과 결과를 한 칸씩(뒤로 버튼). 스위트 레이아웃 규칙.
- 목록 항목: 제목, 날짜, 길이, 상태(대기·진행률·실패·일시 정지). 진행 중 항목은 진행 막대가 부드럽게 찬다.
- 결과 구간
  - 구간 하나 = 한 줄 이상. 시각 표시는 현재 형식(절대 시각·순번·없음)을 따른다(보기 전환: `T` 키).
  - 두 번 누르기 또는 `Enter`: 고치기(D6). `Esc` 취소, `Enter` 저장. 고친 구간은 옆에 작은 점.
  - 오른쪽 클릭: 고치기, 원문으로 되돌리기, 이 구간 다시 듣기(D5, 오디오 있을 때), 여기부터 복사, 구간 지우기.
  - `flag` 구간: 흐린 물결 밑줄 + 툴팁 "인식이 불확실합니다".
- 끌어다 놓기: 창 어디든 파일을 놓으면 대기열에 넣는다. 여러 개 가능(D7).
- 기록 목록 오른쪽 클릭: 이름 바꾸기, 내보내기, Memo로 보내기, 기준 시각 바꾸기, 다시 인식(다른 모델·언어로), 삭제(휴지통 없음 → 확인 창).
- 다중 선택(Shift·Ctrl 클릭, 스위트 규칙): 삭제, 내보내기(폴더 하나에 각각).
- 검색(`/`): 모든 기록의 글에서 찾기. 결과는 기록·구간으로 바로 간다.

### 10.2 실시간 받아쓰기

- `R` 또는 녹음 버튼: 새 기록을 만들고 바로 녹음. 다시 누르면 정지.
- 결과 아래에 "지금 말하는 중" 자리(음량 막대 하나, 흐린 점 세 개). 구간이 끝나면 그 자리에 글이 짧은 등장 애니메이션으로 들어간다.
- 밀린 구간이 있으면 "인식 대기 3" 표시.
- 녹음 중에는 제목 줄의 녹음 점이 천천히 숨 쉰다.

### 10.3 작은 항상 위 모드 (D9)

- `M` 또는 제목 줄 버튼. 창이 가로로 긴 띠(기본 480×120)로 줄고 항상 위.
- 내용: 최근 구간 2~3줄, 녹음 버튼, 원래 크기 버튼. 새 구간이 아래에서 올라온다.
- 위치·크기는 기기 고유로 기억.

### 10.4 설정 창 (대화 상자 창)

| 칸 | 내용 |
|---|---|
| 언어 | 주 언어 콤보, 보조 언어 콤보("없음" 포함). 한 언어 모델이면 잠기고 이유 표시 |
| 인식 | 엔진, 모델, 연산 장치. 모델 옆 "모델 관리" |
| 출력 | 기본 형식, 평문 이음, SRT CRLF, 시각 표시 |
| 실시간 | 마이크, 쉬는 시간, 원본 음성 저장 |
| 정보 | 버전, 라이선스, "Made with Slint", 모델 라이선스 고지 |

### 10.5 모델 관리

- 카탈로그 목록: 이름, 크기, 라이선스, 권장 장치, 지원 언어, 상태(받음·UNIM 것 사용 중·없음).
- 받기: 동의 창(출처·라이선스·크기·고지 원문) → 진행 막대, 취소, 이어받기.
- 지우기: 자기 폴더 것만. UNIM 폴더 것은 "UNIM이 관리합니다"로 잠금.
- 첫 실행에 모델이 없으면 이 화면이 먼저 뜬다. 문구: 크기와 "한 번만 받고 그 뒤로는 인터넷을 쓰지 않습니다".

### 10.6 키

한 글자 키 우선(스위트 접근성 규칙). 수식키 조합은 보조.

| 키 | 동작 |
|---|---|
| `R` | 녹음 시작·정지 |
| `O` | 파일 열기 |
| `E` | 내보내기 메뉴 |
| `C` | 선택 구간(없으면 전체) 복사 |
| `N` | Memo로 보내기 |
| `T` | 시각 표시 전환 |
| `M` | 작은 모드 |
| `/` | 검색 |
| `Delete` | 선택 기록·구간 삭제(확인) |
| `Space` | 선택 구간 다시 듣기 |
| `↑↓`, `Enter`, `Esc` | 이동, 고치기, 취소 |

- 팝업은 제목 줄 클릭·바깥 클릭·`Esc`로 닫힌다(스위트 규칙).
- 모든 상태 변화에 짧은 애니메이션(스위트 원칙): 구간 등장, 진행 막대, 목록 항목 추가·삭제, 작은 모드 전환.
- 접근성: 구간마다 접근성 이름(시각 + 글), 진행률 `ProgressIndicator` 역할, 녹음 상태 변화를 알림으로.

## 11. CLI

`glasslet-cli scribe <명령>`. 스위트 CLI 규약(전역 `--json`, `--config-dir`, 종료 코드 0~4)을 따른다.

```
scribe file <경로|-> [--format srt|txt-time|txt-num|txt|json] [-o <경로>]
                     [--base-time auto|<RFC3339>] [--require-base-time]
                     [--lang <코드>] [--lang2 <코드>|none] [--engine <id>] [--model <id>] [--device auto|gpu|cpu]
                     [--track <n>] [--join lines|paragraph] [--no-save] [--title <말>]
scribe tracks <경로>
scribe listen [--format …] [--mic <id>] [--pause <초>] [--stop-after-silence <초>] [--max <초>] [--keep-audio] [--no-save]
scribe mics
scribe export <기록 id> [--format …] [--base-time <RFC3339>] [-o <경로>]
scribe history list | show <id> | search <말> | delete <id>… [--yes] | to-memo <id> | retime <id> <RFC3339>
scribe model list | download <id> [--yes] | remove <id>
scribe engine list
scribe queue list | add <경로>… | pause | resume | clear [--yes]      # 앱의 대기열 (앱이 없어도 파일만 고친다)
```

- 출력: 결과는 stdout, 진행·경고는 stderr. 진행 줄은 stderr에 사람이 읽는 한 줄(`37% 22:15/1:00:05`)이며 TTY가 아니면 찍지 않는다.
- `--json`
  - 한 번에 끝나는 명령: 스위트 규약 그대로 `{"v":1,"items":[…]}`.
  - `listen`, `file --format json`: 구간마다 한 줄(JSON Lines). 줄마다 `{"v":1,"i":…,"t0":…,"t1":…,"at":…,"lang":…,"text":…}`. 이 두 경우만 예외로 문서화한다(흘려 받는 용도).
- 저장: 기본으로 기록에 남기고 끝에 stderr로 `id <기록 id>`. `--no-save`면 남기지 않는다.
- 비대화형: 묻지 않는다.
  - 모델이 없으면 종료 코드 3과 함께 "glasslet-cli scribe model download <id> --yes" 안내.
  - `model download`는 `--yes`가 있어야 받는다(라이선스 동의). 고지 문구는 stderr에 먼저 찍는다.
  - 기준 시각을 못 정하면 기본은 시각 없이 진행(`txt-time`은 상대 시각 `[+00:01:02]`로). `--require-base-time`이면 종료 코드 1.
- 종료 코드(스위트 전역과 맞춤)
  - 0 성공, 1 실행·입출력 오류(형식 미지원, ffmpeg 없음, 마이크 없음 포함, 메시지로 구분), 2 사용법 오류(모르는 언어 코드 포함), 3 멈춤(모델 없음, `--yes` 없는 동의·삭제), 130 SIGINT.
  - 스크립트가 원인을 가려야 하면 `--json` 오류 객체의 `code` 문자열을 본다: `no-model`, `needs-ffmpeg`, `unsupported-format`, `no-audio-track`, `no-mic`, `no-base-time`, `unsupported-lang`, `engine`.
- SIGINT: 지금 구간 인식까지 마치고 그때까지의 결과를 내보낸 뒤 130. 두 번째 SIGINT는 바로 끝.
- stdin(`-`): 내용으로 형식을 판별한다(symphonia probe). 파일명·수정 시각이 없으므로 기준 시각은 메타데이터 또는 `--base-time`.
- `listen --stop-after-silence <초>`: 그만큼 조용하면 끝(에이전트용). 기본은 끝나지 않음.

## 12. Memo 연동

```rust
fn to_memo(rec: &Record, fmt: Format) -> Result<MemoId, Error> {
    let body = format!("# {}\n\n{}", rec.title, export(rec, fmt, &opts));
    glasslet_memo_core::create(body, MemoMeta { source: Some(format!("scribe:{}", rec.id)), .. })
}
```

- 형식은 설정의 기본 형식. 메모는 일반 메모와 같다(되돌려 연결하지 않음).
- `glasslet-memo-core`에 메모 생성 함수가 공개돼 있는지 착수 때 확인한다. 없으면 Memo 수신함 폴더(단일 인스턴스 방식) 규약을 쓴다.
- 기록이 길면(메모 한 장 상한이 있으면) 상한을 넘는다고 알리고 자르지 않는다. 상한은 Memo 설계 확인.

## 13. 오류와 복구

| 상황 | 동작 |
|---|---|
| 처리 중 꺼짐 | `progress.done_until_s`부터 이어서. 이미 저장된 구간은 다시 하지 않음 |
| 원본 파일이 사라짐 | 실패, "원본 파일을 찾을 수 없습니다". 이미 된 구간은 남김 |
| 원본 파일이 바뀜(크기·수정 시각 다름) | 이어서 하지 않고 처음부터 다시 할지 묻는다(CLI는 실패) |
| 디스크 가득 | 대기열 멈춤, 알림. 녹음 중이면 녹음 정지 후 저장 시도 |
| 모델 파일 손상(로드 실패) | 대기열 멈춤, 모델 관리로 안내(다시 받기) |
| GPU 오류 | CPU로 다시 올리고 계속, 한 번 알림 |
| 기록 JSON 손상 | `record.json.bad-<시각>`으로 옮기고 목록에 "읽지 못한 기록" 표시. 지우지 않음 |

## 14. 보안과 개인정보

- 네트워크는 모델 받기에만 쓴다(Hugging Face, 커밋 고정 주소). 그 밖에는 연결하지 않는다.
- 로그(`glasslet_shell::logfile`)에 전사문, 파일 이름, 경로를 남기지 않는다. 구간 수, RTF, 오류 종류만.
- 기록 폴더 권한 0700/0600. 크래시 덤프에 전사문이 들어가지 않도록 패닉 메시지에 글을 넣지 않는다.
- 동기화하지 않는다(D8). 설정에도 경로·글을 두지 않는다.

## 15. 패키징과 크기

| 항목 | 방식 |
|---|---|
| transcribe.cpp | Linux 정적 링크(CPU + Vulkan). Windows는 `dynamic-backends`(ISA별 CPU DLL + Vulkan DLL, UNIM과 같은 이유) |
| libopus | 정적 링크(BSD) |
| ffmpeg | 묶지 않음. deb/rpm은 `Suggests: ffmpeg`, Flatpak은 `org.freedesktop.Platform.ffmpeg-full` 확장 |
| 마이크 | Linux는 `pw-record`/`parecord`/`arecord` 자식 프로세스(UNIM 방식). deb/rpm `Recommends: pipewire-bin | pulseaudio-utils`. Flatpak 런타임 안에 이 프로그램이 있는지는 미확인 → 착수 때 확인, 없으면 Flatpak만 cpal 사용 검토 |
| 모델 | 묶지 않음. 첫 실행에 받기 |
| 크기 목표 | 실행 파일 증가분 측정 후 기록(transcribe.cpp + symphonia + libopus). 스위트 규칙대로 release 바이너리 크기를 확인한다 |

- Flatpak 권한: `--device=all`이 아니라 오디오만(`--socket=pulseaudio`), 파일은 포털(파일 선택·끌어다 놓기). UNIM 모델 폴더는 읽지 못하므로 건너뛴다.

## 16. 시험

| 대상 | 방법 |
|---|---|
| core 단위 | 기준 시각(파일명 형식 표, 메타데이터·파일명 충돌, 시간대), 내보내기 4형식 골든 파일, SRT 나누기, 순번 재매김, `edited` 반영, 스키마 옮기기 |
| 디코더 | 표본 파일 묶음(공개 FLEURS를 각 형식으로 변환한 것): wav, mp3, flac, ogg, opus, m4a(AAC-LC, HE-AAC), mp4, mkv(Opus), webm, mov, 다중 트랙 mkv. 결과 표본 수·길이 비교 |
| 엔진 통합 | FLEURS ko 10문장 파일 입력 CER(UNIM 수치와 비교), 이어서 하기(중간에 끊고 다시), 취소 |
| 실시간 | `UNIM_VOICE_CAPTURE_CMD` 같은 가짜 마이크(파일을 실시간 속도로 흘림). 실세션 마이크·IME 쓰지 않음 |
| CLI | 종료 코드, stdout/stderr 분리, JSON Lines 파싱, SIGINT |
| 화면 | `tools/iso/iso.sh` + headless sway, 라이트·다크, 좁은 창, 작은 모드, a11y 감사 스크립트 |
| 개인 녹음 | 숫자(CER·RTF)만 기록, 전사문 저장·커밋 금지 |
| 패키지 | deb, rpm, Flatpak, MSI 각각 설치해 파일 전사·녹음·모델 받기 확인(스위트 시험 규칙) |

## 17. 단계

| 단계 | 내용 | 끝 기준 |
|---|---|---|
| S0 | UNIM `unim-asr` 분리(2.3) | unim-voice 동작 그대로, UNIM 테스트 통과 |
| S1 | `glasslet-scribe-core`: 디코더, 파일 작업, 기록, 내보내기 4형식, 기준 시각 | CLI `file`·`export`·`tracks` 동작, 단위 테스트 |
| S2 | 측정 | i3-10100·gofu에서 Nano Q4_K_M RTF, 파일 VAD 비교(에너지 대 Silero), LangId 크기·판별률 |
| S3 | 실시간, 대기열, CLI 나머지 | `listen`, `queue`, `history` |
| S4 | 창: 기본, 결과 고치기, 설정, 모델 관리 | 화면 감사 체크리스트 통과 |
| S5 | 작은 모드, 다시 듣기, Memo 보내기, 보조 언어 | |
| S6 | 패키지 4종 설치 시험, 문서(README, CHANGELOG) | 스위트 릴리스에 포함 |

## 18. 열린 질문

| # | 질문 | 정하는 때 |
|---|---|---|
| Q1 | UNIM 저장소 공개 여부(공개가 아니면 vendor 사본) | S0 |
| Q2 | 파일 VAD: 에너지 대 Silero | S2 |
| Q3 | LangId 모델 크기, 짧은 구간 판별률, 점수 문턱값 | S2 |
| Q4 | Flatpak 안 마이크 캡처 방법 | S3 |
| Q5 | symphonia의 컨테이너별 Opus 패킷 추출, 메타데이터 시각 노출 | S1 |
| Q6 | Memo core 생성 함수·메모 상한 | S5 |
| Q7 | 다시 듣기 재생 라이브러리(cpal 등)와 크기 | S5 |
