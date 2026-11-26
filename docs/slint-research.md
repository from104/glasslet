# Slint 조사 노트 — 리퀴드 글라스, 블러, 디자인 컨셉

작성: 2026-11-26. 웹 검색 결과 기반 조사이며 직접 구현·검증한 내용이 아니다. 아래 "추정"은 문서로 확인하지 못한 부분이다.

## 1. Slint 현황 (2026-11 기준)

- 최신: **1.19** (2026-11-16), 패치 1.19.1 (2026-11-24). 약 2개월 주기 릴리스.
- Rust로 만든 선언형 GUI 툴킷. API: Rust, C++, JavaScript, Python. UI는 `.slint` DSL.
- 렌더러: GPU(FemtoVG, Skia), 소프트웨어, DMA2D, 프레임버퍼 등. 런타임 RAM 300KiB 미만이 목표.
- 라이선스(택1): GPLv3 / Royalty-free(프로프라이어터리 데스크톱·모바일·웹, 사용 사실 표기 필요, 임베디드 제외) / Commercial.
- 1.16부터 **Fluent가 모든 플랫폼의 기본 스타일**이고 다른 내장 스타일은 점진적 폐기 예정.

### 최근 릴리스 요약
| 버전 | 날짜 | 주요 내용 |
|---|---|---|
| 1.15 | 2026-02 | 동적 그리드, struct 양방향 바인딩, Python 타입 힌트, iOS/Android 세이프 에어리어 |
| 1.16 | 2026-04 | `KeyBinding`/`@keys(...)` 단축키, `StyledText`(Markdown), 멀티터치 제스처 |
| 1.17 | 2026-06 | `DragArea`/`DropArea`, `SystemTrayIcon`, `Tooltip`, `RadioGroup`, MCP 서버 내장, `drop-shadow-spread`/`inner-shadow-*`(Skia 전용) |
| 1.18 | 2026-09 | `FlexboxLayout`, 런타임 z-order, 스프링·경로 애니메이션, 실험적 Vello 렌더러, `WindowMoveArea` |
| 1.19 | 2026-11 | `backdrop-blur`(Skia, FemtoVG), 애니메이션 GIF/PNG/WebP, 프로젝트 파일·에디션, `ensure-visible()`, JS/TS 타입 지원 |

### 웹/WebView
- Wasm 빌드는 데모·대시보드용. 일반 웹앱용으로는 비권장.
- Servo WebView 통합은 실험적.

## 2. 블러 효과: 두 종류를 구분해야 한다

### 2-1. 앱 안쪽 블러 — 내장 (`backdrop-blur`, 1.19)
- 반투명 `Rectangle` 위에 적용하는 블러 패널. Skia와 FemtoVG에서 동작.
- 대상은 앱 창 안에서 그 뒤에 그려진 UI. 창 뒤 바탕화면은 대상이 아님(추정).

### 2-2. 창 뒤(바탕화면·다른 창) 블러 — 내장 없음, OS API 직접 호출
- OS 컴포지터가 처리한다. 창을 투명하게 만든 뒤 OS에 요청해야 한다.
- 방법: Slint winit 백엔드에서 `with_winit_window`로 네이티브 핸들을 얻는다.
  - Windows: `DwmSetWindowAttribute`로 Mica(`DWMSBT_MAINWINDOW`)·Acrylic(`DWMSBT_TRANSIENTWINDOW`). 실제로 이 방식으로 Slint 창에 적용한 서드파티 크레이트가 있음(`slint-ui-templates`).
  - macOS: `window-vibrancy`의 `apply_vibrancy` (macOS 10.10+).
  - Linux: `window-vibrancy` 미지원. 블러는 컴포지터가 제어(KDE 등은 별도 요청 경로 필요).
- Windows `apply_blur`/`apply_acrylic`은 일부 빌드(Win11 22621, 22000 등)에서 리사이즈·드래그 시 버벅임이 알려져 있음. Mica는 Win11 전용.
- 전제 조건: `.slint`에서 창 배경 `transparent`, winit 백엔드.

> **Glasslet 규칙과의 충돌**: CLAUDE.md는 "Glass is drawn. Never depend on compositor blur."로 못 박고 있다. 위 2-2는 이 규칙과 정면으로 충돌하므로, 선택한다면 옵션 기능(플랫폼별, 실패 시 그려진 글라스로 폴백)으로만 고려한다.

## 3. 리퀴드 글라스(굴절) 구현 가능성

### 3-1. 기본 기능으로는 불가
- `.slint`에는 커스텀 셰이더나 굴절 속성이 없다. 내장은 블러·그림자·그라디언트 수준.

### 3-2. 셰이더를 붙이는 경로
- `set_rendering_notifier()`로 언더레이/오버레이를 그리거나, 외부에서 만든 텍스처를 `slint::Image`로 가져와 `Image` 요소에 표시한다.
  - wgpu: `Image::try_from<wgpu::Texture>()`, `BackendSelector::require_wgpu_XX()` (현재 `unstable-wgpu-*` 기능 플래그).
  - OpenGL: 공식 예제 `opengl_texture`, `opengl_underlay` (**FemtoVG-OpenGL 경로와 맞음**).
- 공식 예제 `wgpu_texture`: `BeforeRendering`에서 wgpu로 효과를 텍스처에 그리고, 그 텍스처를 `Image`로 가져와 Slint 장면과 함께 렌더링. `shader.wgsl` 포함.

### 3-3. 굴절시킬 수 있는 대상
| 대상 | 가능 여부 | 비고 |
|---|---|---|
| 직접 렌더링하는 배경(이미지, 그라디언트, 영상, 직접 그린 장면) | 가능 | 같은 패스에서 배경을 샘플링하고, 버튼 모양 SDF(둥근 사각형 높이장)로 UV를 휘게 함 |
| Slint가 그린 다른 위젯 | 어려움 | 장면을 먼저 텍스처로 렌더링한 뒤 후처리하는 구조 필요(`SkiaWGPURenderer::render_to_texture` 등). 구조 변경이 큼. 뒤 레이어를 별도 `Image`로 직접 렌더링하는 설계가 현실적 |
| OS 바탕화면·다른 창 | 사실상 불가 | 앱이 해당 픽셀을 읽을 수 없음. 블러+색조까지만 가능 |

### 3-4. 리퀴드 글라스 셰이더 구성 요소(웹 구현 참고)
- 둥근 사각형 SDF + 필(pill) 베벨 높이장
- 양면(biconvex) 굴절, 색수차(dispersion)
- 미리 블러한 배경의 가장자리 가중 샘플링
- 프레넬 반사, 스페큘러 하이라이트, 그림자

### 3-5. 현실적 선택지
1. **가볍게**: 반투명 + 블러 + 안쪽 그림자·하이라이트(그라디언트, `inner-shadow-*`)로 볼록 유리처럼 보이게 한다. 굴절은 없다. Glasslet의 "Glass is drawn" 규칙과 일치.
2. **제대로**: 배경을 직접 렌더링(GL/wgpu)하고 버튼 영역에만 굴절 셰이더 적용.
3. **Glasslet 관점의 비용**: 목표 순서가 "pretty, powerful, small, fast". wgpu 도입은 바이너리 크기에 큰 영향을 줄 수 있으므로, 추가하기 전에 `target/release/glasslet` 크기를 반드시 확인한다. FemtoVG 렌더러(OpenGL)를 유지하려면 OpenGL 텍스처 경로가 크기 면에서 유리할 가능성이 있다(추정, 미검증).

## 4. 리퀴드 글라스 외 2026 UI 디자인 컨셉

2026 흐름은 두 갈래: Apple의 조용한 글래스 지향 vs Google의 대담하고 탄력 있는 표현. 글라스 계열은 접근성(가독성) 불만이 설문에서 나온다.

| 컨셉 | 특징 | Slint 적용 |
|---|---|---|
| Material 3 Expressive | 큰 둥근 모서리, 대비되는 도형, 강한 타이포, 에너지 있는 모션. Google 논문(CHI 2026)에서 시선 고정 33%, 작업 완료 20% 빨라졌다고 보고 | Material 컴포넌트 자체 구현 있음 + 스프링 애니메이션(1.18). 쉬움 |
| Bento Grid | 크기 다른 모듈형 카드. 블록 크기에 의미가 있어야 함 | `FlexboxLayout`, `GridLayout`. 쉬움 |
| 네오브루탈리즘 | 두꺼운 윤곽선, 하드 오프셋 그림자, 각진 도형 | border + 오프셋 `drop-shadow`. 가장 단순 |
| 클레이모피즘 | 부풀어 오른 점토감, 파스텔, 큰 반경, 부드러운 음영 | `inner-shadow-*`(Skia 전용) + 그라디언트 |
| 모션 피직스 | 무게와 탄성 있는 애니메이션 | 스프링·경로 애니메이션(1.18) |
| 프로그레시브 블러, 모던 스큐어모피즘 | 모바일 앱 트렌드 | `backdrop-blur`로 일부 가능 |
| 칼름 디자인 + 마이크로인터랙션 | 미니멀 유지, 작은 피드백 모션 | 업무용 도구에 안전 |

## 5. 참고
- 한글 IME: 2024년 한국 개발자가 `LineEdit`에서 입력이 표시되지 않는다는 이슈(slint-ui/slint#5089)를 올린 적이 있다. 해결 여부는 확인하지 못했으니 직접 검증할 것.
- 비교(2026-06 사용기): 데스크톱 패키징은 Tauri가 강점, egui는 Rust 코드가 단순하나 제품 UI 도구로는 한계. 임베디드·소형 기기는 Qt/Slint가 일반적 선택.

## 6. 출처
- slint.dev 블로그: 1.15, 1.16, 1.17, 1.18, 1.19 릴리스 노트, 기본 스타일 변경 글(default-native-style-change)
- slint.dev 홈, github.com/slint-ui/slint 릴리스·LICENSE.md·FAQ.md
- docs.slint.dev: wgpu 모듈, Web 플랫폼 가이드
- docs.rs: window-vibrancy, slint-ui-templates
- Microsoft Learn: Windows 앱 Materials(Mica, Acrylic)
- Slint 저장소 examples: wgpu_texture, opengl_texture, opengl_underlay
