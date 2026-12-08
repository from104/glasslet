# 보드 메모를 보드 창 하나로: 연구 (2026-12-08)

> 질문(기현님): 보드에 놓인 메모가 저마다 OS 창이라 작업 표시줄·Alt+Tab에 따로 잡힌다.
> 보드와 메모를 OS 창 하나로 만들 수 있나?
> 이 문서는 조사와 작은 시험까지만 다룬다. Memo 코드는 아직 바꾸지 않았다.
>
> 표시: **[실측]** 이번에 직접 돌려 본 것, **[소스]** 소스를 읽어 확인한 것, **[미확인]** 둘 다 아닌 것.

## 0. 결론

**물어본 방법(창 안 가상 프레임)은 Slint로 된다.** 보드 창 하나 안에 메모 프레임을 그려
끌기, 크기 바꾸기, 동적 z순서, 프레임마다 글 편집과 포커스까지 작은 시험에서 돌아갔다
(§3, 네이티브 Wayland 헤드리스 sway). 이 길은 구조상 OS 창이 보드 하나뿐이라
작업 표시줄·Alt+Tab 문제가 **확실히** 사라진다. 덤으로 네이티브 Wayland 배치,
헤드리스 시험, Android 보드도 얻는다. 대신 `MemoWindow`(1005줄)를 창과 프레임이 함께 쓰는
본문으로 떼어 내고, `main.rs`의 창 단위 배선을 모델 기반으로 바꾸는 큰 공사다.
대략 **사흘 안팎**으로 보는데, 실제 메모 본문(렌더 보기, 창마다 붙은 이벤트 훅)은
시험에 넣지 않았으므로 거친 추정이다.

**더 작은 길도 있다.** 보드 메모를 계속 따로 된 창으로 두되 "도구 창"으로 표시한다
(Linux는 Qt `Qt::Tool` → `_NET_WM_WINDOW_TYPE_UTILITY`, Windows는 소유 창에서
`WS_EX_APPWINDOW` 빼기). 고칠 곳은 `glasslet_shell::window::keep_above` 근처와
vendor 두 군데(Qt 백엔드, winit)이고 저장 형식과 보드 기능의 동작은 그대로다.
다만 메모를 처음부터 도구 창·소유 창으로 만들어야 하고, Windows에는 winit 쪽 함정이
셋 있다(§2.2). 품은 **반나절에서 하루**다. 효과는 GNOME(mutter)에서만 실측했고,
실제 GNOME 셸 화면, KWin, Windows는 **[미확인]**이다.

**권하는 쪽:** 작업 표시줄에서 빼는 것만이 목적이면 작은 길이 싸고 빠르다.
네이티브 Wayland나 Android 보드까지 볼 생각이면 처음부터 큰 길로 가는 편이 낫다.
둘 중 무엇을 할지는 기현님이 정할 일이다.

## 1. 지금 무엇이 왜 잡히나

보드 메모는 진짜 `MemoWindow`이고, 보드 안에 묶어 두려고
`keep_above`로 부모를 건다(X11 `WM_TRANSIENT_FOR`, Windows 소유 창).
부모만 걸었을 뿐 창 종류는 "보통 창" 그대로다.

### GNOME (gofu: GNOME Wayland, Glasslet은 Qt xcb로 XWayland 위에서 돈다)

- **[실측]** mutter 50.1을 격리해서 띄우고(`--headless`, 자체 D-Bus, Xwayland),
  보드 하나와 메모 둘을 열어 `xprop`로 봤다. 보드 메모는
  `_NET_WM_WINDOW_TYPE_NORMAL`, `WM_TRANSIENT_FOR = 보드`,
  `_NET_WM_STATE`에 `SKIP_TASKBAR`가 없다.
- **[소스]** mutter `meta_window_recalc_skip_features`: `NORMAL` 창은 부모가
  있어도 앱이 준 skip 힌트만 따른다. 부모가 있으면 자동으로 빠지는 것은
  `DIALOG`·`MODAL_DIALOG`이고, `UTILITY`는 종류만으로 늘 빠진다.
- **[소스]** mutter `in_tab_chain`은 `skip_taskbar` 창을 Alt+Tab 목록에서 뺀다.
  gnome-shell `altTab.js`도 `!w.skip_taskbar`로 거르고, `shell-app.c`는
  skip 창을 앱의 창 수에 넣지 않는다(독의 점, 창 미리보기).
- **[미확인]** 헤드리스 mutter에는 셸이 없어서 실제 독과 Alt+Tab 화면은 보지 못했다.
  위 판단은 mutter가 창에 되써 주는 `_NET_WM_STATE`와 소스에 기댄다.

### KDE (KWin)

- **[소스]** KWin `TabBoxHandlerImpl::clientToAddToList`는 `wantsTabFocus()`인 창만
  넣는다. `wantsTabFocus()`는 "보통 창 또는 대화 상자이고 포커스를 받는 창"이다.
  그래서 보드 메모(보통 창)는 Alt+Tab에 나온다. `UTILITY`는 빠진다.
  `SKIP_TASKBAR` 힌트만으로는 KWin Alt+Tab에서 빠지지 않는다
  (`_KDE_NET_WM_STATE_SKIP_SWITCHER`가 따로 있다).
- **[소스·미확인]** Plasma 작업 관리자는 utility 창을 작업 표시줄에 두지 않는다
  ([KDE 버그 368956](https://bugs.kde.org/show_bug.cgi?id=368956)의 설명).
- **[미확인]** 격리된 `kwin_x11`은 띄웠지만 D-Bus 스크립트 질의가 시간을 넘겨서
  KWin의 판정을 직접 읽지 못했다.

### Windows

- **[소스]** vendor winit `platform_impl/windows/window.rs`: 소유자 없이 만든 창에는
  `ON_TASKBAR` 플래그가 붙고, 이것이 `WS_EX_APPWINDOW`가 된다.
  `WS_EX_APPWINDOW`는 소유 창이라도 작업 표시줄과 Alt+Tab에 억지로 올린다.
  Glasslet은 창을 만든 **뒤에** `SetWindowLongPtrW(GWLP_HWNDPARENT)`로
  소유자만 바꾸므로 이 스타일이 그대로 남는다.
- **[소스]** winit `window_state.rs`의 `apply_diff`는 플래그가 바뀔 때마다
  `GWL_EXSTYLE`을 플래그에서 다시 쓴다. 손으로 `WS_EX_APPWINDOW`를 지워도
  항상 위·최대화 같은 변화가 오면 되살아난다.
- **[소스]** winit의 `set_skip_taskbar`는 `ITaskbarList::DeleteTab`만 부른다.
  작업 표시줄 단추는 지우지만 스타일은 그대로라서 Alt+Tab에는 남는 것으로 보인다 **[미확인]**.
- **[미확인]** Windows 실기 확인은 하지 않았다.

## 2. 작은 길: 도구 창으로 표시하기

### 2.1 Linux(X11/XWayland): Qt 창을 `Qt::Tool`로

- **[실측, mutter 50.1]** 보드 메모 하나는 `_NET_WM_STATE`에 `SKIP_TASKBAR`·`SKIP_PAGER`를
  (EWMH 메시지로) 넣고, 다른 하나는 창 종류를 `UTILITY`로 바꿨다. 둘 다 mutter가
  `SKIP_TASKBAR`·`SKIP_PAGER`로 받아들였다.
- **[실측]** 창을 거뒀다가(unmap) 다시 띄우자 **상태 힌트 쪽은 사라졌고**
  (`_NET_WM_STATE`가 지워진 뒤 `FOCUSED`만 남음), **`UTILITY` 쪽은 그대로 빠졌다.**
  보드를 닫았다 열면 메모 창도 거둬졌다 다시 뜨므로, 상태 힌트는 띄울 때마다
  다시 넣어야 한다. 창 종류는 창에 남는다.
- **[실측]** `UTILITY` 메모도 키 포커스를 받았고(`_NET_ACTIVE_WINDOW`가 그 창),
  다른 앱(xterm)에 포커스가 가도 보이는 채로 남았다.
- **[소스]** Qt xcb는 띄울 때마다 창 플래그로 `_NET_WM_WINDOW_TYPE`을 다시 쓴다
  (`Qt::Tool` → `UTILITY`). `_NET_WM_STATE`는 기존 값과 합쳐서 쓴다.
  그러니 바깥에서 `xprop`처럼 종류를 써 넣는 것이 아니라, Qt 창 자체에
  `Qt::Tool` 플래그를 주는 것이 맞다. 그래야 Qt가 다시 띄울 때 지우지 않는다.
- **[소스]** mutter는 skip 창에서 최소화 기능을 뺀다. 보드 메모는 원래 보드와
  함께 최소화되므로 잃는 것이 없다.

**고칠 곳.** `vendor/slint/i-slint-backend-qt/qt_window.rs`의
`glasslet::set_transient_parent` 옆에 창 플래그를 바꾸는 함수를 하나 더 둔다
(부모가 있으면 `Qt::Tool`, 없으면 `Qt::Window`). `keep_above(child, Some(board))`가
그것도 부른다. 메모를 바탕으로 끌어내면 `keep_above(child, None)`이 보통 창으로
돌려 놓는다. 주의할 점이 셋 있다(1과 3은 agy 검토에서 나옴).

1. **처음 열 때는 보이기 전에 정한다.** 창 종류는 창 관리자가 띄울 때(map) 읽는다.
   지금 `set_transient_parent`는 보이기 전에도 `winId()`를 불러 X 창을 미리 만드는데,
   플래그를 그보다 먼저 정해야 한 번에 맞는 종류로 뜬다.
2. **보이는 창의 종류는 그 자리에서 바꿀 수 있다.** Qt xcb의 `QXcbWindow::setWindowFlags`는
   항상 위 힌트가 바뀔 때만 창을 다시 만들고, 그 밖에는 `_NET_WM_WINDOW_TYPE`을 바로 다시 쓴다
   **[소스]**. vendor Qt 백엔드의 `set_on_top`이 이미 보이는 창에 `overrideWindowFlags` +
   `windowHandle()->setFlags`를 쓰는 것과 같은 길이다. mutter는 보이는 창의 종류가 바뀌어도
   곧바로 skip을 적용했다 **[실측]**. 그러니 끌어 넣기·빼기 때 창을 거뒀다 다시 띄울 필요는 없다.
   (`QWidget::setWindowFlags`를 부르면 창을 숨기므로 그것은 쓰지 않는다.)
   KWin이 보이는 창의 종류 변경을 따르는지는 **[미확인]**이다.
3. KWin에는 `Qt::Tool` 창 포커스가 팝업 뒤에 돌아오지 않는 오래된 버그가 있다
   ([KDE 버그 439027](https://bugs.kde.org/show_bug.cgi?id=439027)). 보드 메뉴 창(`MenuWindow`,
   포커스를 잃으면 닫힌다)을 닫은 뒤 포커스가 제자리로 돌아오는지, 보드 안 핀의
   `window::raise`(X11 `ConfigureWindow ABOVE`)가 `UTILITY` 창에서도 먹는지
   mutter와 KWin에서 확인해야 한다 **[미확인]**.

### 2.2 Windows: 소유 창이면 `WS_EX_APPWINDOW`를 끄기

- 원인이 winit 플래그에 있으므로 고치는 곳도 vendor winit이다. "Glasslet patch"로
  `WindowExtWindows`에 소유자를 바꾸는 함수를 하나 더한다. 이 함수는 `GWLP_HWNDPARENT`를 바꾸고
  `ON_TASKBAR` 플래그를 함께 뒤집는다(소유자가 있으면 끔). 그러면 `apply_diff`가 다시 써도
  `WS_EX_APPWINDOW`가 되살아나지 않는다. 이미 보이는 창이면 작업 표시줄이 바로
  따라오도록 `DeleteTab`/`AddTab`도 부른다(winit `set_skip_taskbar`가 쓰는 길).
- `keep_above`의 Windows 쪽 코드는 지금의 `SetWindowLongPtrW` 대신 그 함수를 부른다.
- **처음부터 소유 창으로 만든다.** 지금 `keep_above`는 `ui.show()` 뒤(`when_ready`)에야
  불리므로 메모가 잠깐 작업 표시줄에 떴다 사라진다. 보드가 이미 열려 있으면 winit의
  `with_owner_window`로 만들 때 소유자를 주는 것이 맞다. Slint가 창 속성을 넘기는 길은
  vendor 쪽에서 확인해야 한다 **[미확인]**.
- **winit 쪽 함정 셋 (agy, [소스]).** ① `apply_diff`는 보이는 창의 플래그가 바뀌면
  `ShowWindow(SW_SHOW)`를 불러 포커스를 가져갈 수 있다. 소유자 함수는 `ON_TASKBAR`만 바꾸고
  스타일은 직접 써서 이 길을 피한다. ② 최소화된 창에는 `GWL_EXSTYLE`을 쓰지 않는다.
  ③ 탐색기가 다시 시작되면(`TASKBAR_CREATED`) winit가 `skip_taskbar` 값으로
  `AddTab`/`DeleteTab`을 다시 부른다. 그러니 소유자 함수가 `skip_taskbar`도 같이 맞춰야
  탐색기 재시작 뒤에 보드 메모가 작업 표시줄에 되살아나지 않는다.
- Alt+Tab 목록은 누를 때마다 새로 계산되지만, 보이는 창의 스타일만 바꾸면 작업 보기(Task View)가
  바로 따라오지 않을 수 있다 **[미확인]**. 그때는 숨겼다 보이기가 필요하다.
- `WS_EX_TOOLWINDOW`는 첫 선택이 아니다. Glasslet 창은 테두리가 없어(`no-frame`)
  제목 표시줄 걱정은 없지만, 소유 창에서 `WS_EX_APPWINDOW`만 빼도 작업 표시줄과 Alt+Tab에서 빠지기 때문이다
  ([Microsoft 문서: Extended Window Styles](https://learn.microsoft.com/windows/win32/winmsg/extended-window-styles),
  [Raymond Chen: 어떤 창이 Alt+Tab에 나오나](https://devblogs.microsoft.com/oldnewthing/20071008-00/?p=24863):
  소유 창 무리는 하나만 대표로 나오고, `WS_EX_APPWINDOW`는 "소유자가 없는 척"하게 만든다) **[소스·미확인]**.

### 2.3 작은 길로 잃는 것과 남는 것

| 항목 | 결과 |
|---|---|
| 끌어 넣기·빼기, 미끄러지는 이동 | 동작은 같다. 들어가고 나갈 때 창 종류가 바뀐다(Linux는 그 자리에서, Windows는 소유자 함수로). 그 순간 깜박임이나 포커스 변화가 없는지 확인 필요 |
| 보드 안 핀(`window::raise`) | 같은 코드. `UTILITY` 창에서 먹는지는 확인 필요 |
| 메모마다 불투명도, 색, 검색 빛 | 그대로 |
| 동기화(`board.json`, `settings.json`) | 그대로. 저장 형식이 바뀌지 않음 |
| 바탕 메모 | 보통 창 그대로 (작업 표시줄에 남음) |
| 네이티브 Wayland | 지금처럼 시스템이 배치. 바뀌는 것 없음 |
| Android | 보드 창이 없으므로 영향 없음 |

## 3. 큰 길: 보드 창 안에 메모를 그리기

### 3.1 Slint로 되나

- **동적 z순서 [소스]** vendor Slint 컴파일러 `passes/z_order.rs`가 상수가 아닌
  `z` 바인딩을 동적 정렬로 처리한다. 반복 요소에도 붙는다. 앞으로 가져오기는 모델의
  `z`만 올리면 되고, 모델 순서를 바꿀 필요가 없다. 그래서 편집 중인 글과 커서가 유지된다.
- **시험 [실측]** (아래 3.2)
- **IME [미확인, 중간 위험]** 한 창 안의 여러 `TextInput`은 목록 창(검색칸)에서 이미 쓴다.
  조합 창 위치도 포커스를 가진 입력 칸 기준이다. 다만 Qt 백엔드의 포커스 변경 처리
  (`qt_window.rs` `handle_focus_change`)는 `QInputMethod`를 확정·초기화하지 않는다(agy, [소스]).
  한글을 조합하던 중에 다른 프레임을 누르면 조합 중인 글자가 옆 프레임으로 넘어갈 수 있다.
  프레임을 바꿀 때 조합을 확정하는 처리가 필요하다.
- **포커스와 키** 한 창이므로 Slint 포커스는 하나다. 메모 단축키(한 글자 키,
  F2, Esc 등)를 지금은 창마다 받는데, 이것을 "포커스 가진 프레임"으로 보내도록
  고쳐야 한다. `OsModifiers`(고정 키)는 보드 창 하나에 걸면 되지만, 지금은 창이
  포커스를 잃을 때만 눌림 상태를 지운다. 프레임 사이로 옮길 때 고정된 Ctrl/Alt가
  넘어가도 되는지 정해야 한다(고정 키는 원래 다음 키 하나까지 살아 있으므로 그대로 두는 쪽이 맞아 보인다).
- **보드 밖으로 끌어내기** 프레임을 보드 밖으로 끌면 그 자리에서 OS 창을 새로 만들고
  누르고 있는 포인터를 넘겨받아야 한다. 이것은 플랫폼마다 다르고 Slint에 길이 없다.
  지금의 "앵커에 놓으면 미끄러져 나감" 방식(놓은 뒤 창을 만듦)을 그대로 쓰는 것이 현실적이다.

### 3.2 작은 시험

작업 공간 밖의 작은 크레이트(vendor Slint·winit 그대로, FemtoVG)로 보드 창 하나에
메모 프레임 셋을 그렸다. 프레임마다 제목 줄(끌기), 오른쪽 아래 손잡이(크기),
`TextInput` 본문이 있고, `z`는 모델 값에 묶었다. 헤드리스 sway(네이티브 Wayland)에서
`tools/vp`로 누르고 끌고, `wtype`으로 쳤다. **[실측]**

- 본문을 누르면 그 프레임이 맨 앞으로 오고 글이 그 프레임에 들어갔다("첫 메모abc").
- 제목 줄을 끌자 프레임이 따라 움직였다(40,50 → 440,377).
- 손잡이를 끌자 크기가 바뀌었다(240×180 → 320×240).
- 다른 프레임을 누르면 포커스가 옮겨 가고, 앞으로 온 프레임에 친 글이 그 프레임에만 들어갔다
  ("둘째Y", "셋째X"). 앞으로 가져오기(`z` 변경) 뒤에도 각 프레임의 글이 그대로였다.
- 지금 앱은 네이티브 Wayland에서 메모 자리를 정하지 못하는데(MEMO-BOARD "Native Wayland"),
  창 안 프레임은 같은 환경에서 자리가 정확했다.

보지 않은 것: 한글 조합(IME), 접근성(스크린 리더가 프레임을 창처럼 읽는지),
200개쯤 많은 프레임에서의 그리기 속도.

### 3.3 드는 품

- `MemoWindow`는 `Window`를 물려받은 1005줄 컴포넌트다(속성·콜백 61개). 본문을
  `MemoBody inherits Rectangle`로 떼어 내고, 창 메모와 보드 프레임이 함께 쓰게
  나눠야 한다.
- `main.rs`는 메모를 창 단위로 다룬다(`wins: Vec<Win>`, `set_*` 호출 193곳,
  `on_*` 콜백 58곳). 보드 메모는 보드 창 안 모델의 한 줄(색인)이 되므로,
  콜백이 "어느 프레임"을 들고 오도록 바꿔야 한다.
- 지금 OS 창을 써야 돌아가는 보드 기능(`keep_above` 6곳, 보드 안 `Mover::move_within`·
  `resize_within`, `window::raise`, 끌어 넣기 앵커와 미끄러짐 61·8곳, 메모마다
  `restore_place`, 메모의 `MenuWindow`)은 보드 안에서는 모두 좌표 계산으로 바뀐다.
  일은 많지만 오히려 단순해지는 쪽이다(창 관리자를 기다리거나 이기려 하지 않아도 됨).
- 바탕 ↔ 보드 이동은 "창 하나를 없애고 프레임 하나를 만들기"(또는 반대)가 된다.
  지금처럼 같은 창이 미끄러져 들어가는 모습은 따로 흉내 내야 한다
  (보드 가장자리까지는 창을, 안에서는 프레임을 움직임).
- 실제 작업 시간 예상(에이전트 기준): 본문 분리 반나절, 모델 배선과 키 보내기 하루,
  끌어 넣기·빼기와 핀·검색 다시 맞추기 반나절에서 하루, 시험(GNOME·KDE·Windows·헤드리스)
  반나절, 프레임 사이 한글 조합 확정 반나절. 합쳐서 **사흘 안팎**. 실제 렌더 보기와 창별 이벤트 훅은 시험하지 않았으므로 거친 추정이다.

### 3.4 얻는 것과 잃는 것

| | 한 창(가상 프레임) |
|---|---|
| 작업 표시줄·Alt+Tab | 보드 하나만 남음 (확실함) |
| 네이티브 Wayland | **얻음.** 지금은 메모 자리를 둘 수 없지만 창 안 좌표는 늘 맞음 |
| 헤드리스 시험 | **얻음.** sway 안에서 끌기·겹침까지 그대로 시험됨 |
| Android | **얻을 수 있음.** 보드를 한 화면 안 자유 배치로 열 수 있음(지금은 목록만) |
| 메모를 보드 밖으로 띄우기 | 보드 밖으로 끌어내면 바탕 메모로 바뀌는 지금 규칙과 같음. 보드 메모는 원래 보드 밖에 못 나가므로 잃는 것이 적음 |
| 여러 모니터 | 보드 메모는 원래 보드 안에 묶여 있어 차이 없음 |
| 메모마다 불투명도 | 프레임 배경의 알파로 그대로 됨. 다만 보드 유리 위에 겹쳐 그려지므로 "바탕 화면이 비쳐 보이는" 정도는 달라짐 |
| 보드 안 핀 | 가장 큰 `z`를 고정하면 됨 |
| 보드 밖 항상 위 | 원래 보드 메모는 보드 밖에서 항상 위가 아님(기현님 12-02 규칙). 차이 없음 |
| 애니메이션 | 창 이동 대신 속성 애니메이션이라 끊김이 덜함 |
| 접기(fold)·색·동기화 | 저장 형식(`board.json` 카드 `x y w h`)이 이미 보드 기준 좌표라 그대로 씀 |

## 4. 고르면 할 일

1. **작은 길을 고르면:** Qt 플래그 함수와 winit 소유자 함수를 두고 `keep_above`가 둘을 부르게 한다.
   격리된 mutter·KWin에서 보드 열기·닫기·끌어 넣기·빼기 뒤 창 종류를 확인하고,
   Windows는 VM에서 확인한다.
2. **큰 길을 고르면(지금이든 나중이든):** 네이티브 Wayland나 Android 보드까지 얻는다.
   `MemoBody` 분리부터 하고, 그 전에 실제 렌더 보기와 창마다 붙은 이벤트 훅(`main.rs`의
   `native::on_event` 네 곳)을 프레임에서 어떻게 받을지 먼저 본다. 작은 길을 먼저 했어도
   버릴 것은 없다(바탕 메모는 계속 OS 창이므로).

## 5. 출처

- 교차 검증: agy(2026-12-08)가 §2의 Windows 함정과 Qt 플래그 시점, §3의 IME·고정 키·끌어내기 문제를 지적했고, 모두 반영했다. 다만 "보이는 창의 종류는 띄울 때만 읽힌다"는 지적은 mutter 실측과 Qt 소스로 반박되어 §2.1에 바로잡았다.

- mutter `src/core/window.c` `meta_window_recalc_skip_features`, `src/core/display.c` `in_tab_chain`
  ([GNOME/mutter](https://gitlab.gnome.org/GNOME/mutter), main, 2026-12-08)
- gnome-shell `js/ui/altTab.js`, `src/shell-app.c` ([GNOME/gnome-shell](https://gitlab.gnome.org/GNOME/gnome-shell))
- KWin `src/tabbox/tabbox.cpp`, `src/window.cpp` `wantsTabFocus` ([KDE/kwin](https://invent.kde.org/plasma/kwin))
- Qt `src/plugins/platforms/xcb/qxcbwindow.cpp` ([qt/qtbase](https://code.qt.io/cgit/qt/qtbase.git), dev)
- vendor winit `src/platform_impl/windows/{window.rs,window_state.rs}`, vendor Slint `i-slint-compiler/passes/z_order.rs`
- [KDE 버그 368956](https://bugs.kde.org/show_bug.cgi?id=368956), [KDE 버그 439027](https://bugs.kde.org/show_bug.cgi?id=439027)
