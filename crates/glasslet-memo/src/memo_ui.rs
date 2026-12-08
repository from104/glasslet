//! A memo on screen: its own window on the desktop, or (later) a frame in a
//! board window. main.rs reaches a memo only through this, with the names
//! Slint gives MemoWindow (docs/MEMO-BOARD-FRAMES-PLAN.md step 2).

use crate::{MdLine, MemoWindow, MenuEntry, Tint};
use slint::{ComponentHandle, ModelRc, SharedString};

pub enum MemoUi {
    Window(MemoWindow),
}

pub struct MemoUiWeak(slint::Weak<MemoWindow>);

impl MemoUiWeak {
    pub fn upgrade(&self) -> Option<MemoUi> {
        self.0.upgrade().map(MemoUi::Window)
    }
}

impl MemoUi {
    pub fn clone_strong(&self) -> MemoUi {
        match self {
            MemoUi::Window(w) => MemoUi::Window(w.clone_strong()),
        }
    }
    /// Its own window (a desktop memo).
    pub fn memo_window(&self) -> Option<&MemoWindow> {
        match self {
            MemoUi::Window(w) => Some(w),
        }
    }
    pub fn show(&self) -> Result<(), slint::PlatformError> {
        match self {
            MemoUi::Window(w) => w.show(),
        }
    }
    pub fn hide(&self) -> Result<(), slint::PlatformError> {
        match self {
            MemoUi::Window(w) => w.hide(),
        }
    }
    pub fn as_weak(&self) -> MemoUiWeak {
        match self {
            MemoUi::Window(w) => MemoUiWeak(w.as_weak()),
        }
    }
    pub fn window(&self) -> &slint::Window {
        match self {
            MemoUi::Window(w) => w.window(),
        }
    }
    pub fn set_tint(&self, v: Tint) {
        match self {
            MemoUi::Window(w) => w.set_tint(v),
        }
    }
    pub fn get_tint(&self) -> Tint {
        match self {
            MemoUi::Window(w) => w.get_tint(),
        }
    }
    pub fn set_tint_names(&self, v: ModelRc<SharedString>) {
        match self {
            MemoUi::Window(w) => w.set_tint_names(v),
        }
    }
    pub fn set_tint_pick(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_tint_pick(v),
        }
    }
    pub fn set_motion(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_motion(v),
        }
    }
    pub fn set_on_top(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_on_top(v),
        }
    }
    pub fn get_read_only(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_read_only(),
        }
    }
    pub fn set_source(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_source(v),
        }
    }
    pub fn get_source(&self) -> SharedString {
        match self {
            MemoUi::Window(w) => w.get_source(),
        }
    }
    pub fn set_memo_title(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_memo_title(v),
        }
    }
    pub fn set_view_mode(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_view_mode(v),
        }
    }
    pub fn get_view_mode(&self) -> SharedString {
        match self {
            MemoUi::Window(w) => w.get_view_mode(),
        }
    }
    pub fn set_rendered(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_rendered(v),
        }
    }
    pub fn set_lines(&self, v: ModelRc<MdLine>) {
        match self {
            MemoUi::Window(w) => w.set_lines(v),
        }
    }
    pub fn get_lines(&self) -> ModelRc<MdLine> {
        match self {
            MemoUi::Window(w) => w.get_lines(),
        }
    }
    pub fn set_glow(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_glow(v),
        }
    }
    pub fn set_outside_change(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_outside_change(v),
        }
    }
    pub fn set_baskets(&self, v: ModelRc<MenuEntry>) {
        match self {
            MemoUi::Window(w) => w.set_baskets(v),
        }
    }
    pub fn set_in_board(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_in_board(v),
        }
    }
    pub fn set_remind_text(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_remind_text(v),
        }
    }
    pub fn get_remind_text(&self) -> SharedString {
        match self {
            MemoUi::Window(w) => w.get_remind_text(),
        }
    }
    pub fn set_reminds(&self, v: ModelRc<MenuEntry>) {
        match self {
            MemoUi::Window(w) => w.set_reminds(v),
        }
    }
    pub fn set_notice(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_notice(v),
        }
    }
    pub fn get_notice(&self) -> SharedString {
        match self {
            MemoUi::Window(w) => w.get_notice(),
        }
    }
    pub fn set_notice_ok(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_notice_ok(v),
        }
    }
    pub fn get_notice_ok(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_notice_ok(),
        }
    }
    pub fn set_edit_line(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_edit_line(v),
        }
    }
    pub fn get_edit_line(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.get_edit_line(),
        }
    }
    pub fn set_edit_text(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_edit_text(v),
        }
    }
    pub fn set_edit_cursor(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_edit_cursor(v),
        }
    }
    pub fn get_render_has_selection(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_render_has_selection(),
        }
    }
    pub fn set_ctx_items(&self, v: ModelRc<MenuEntry>) {
        match self {
            MemoUi::Window(w) => w.set_ctx_items(v),
        }
    }
    pub fn set_ctx_open(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_ctx_open(v),
        }
    }
    pub fn set_ctx_x(&self, v: f32) {
        match self {
            MemoUi::Window(w) => w.set_ctx_x(v),
        }
    }
    pub fn set_ctx_y(&self, v: f32) {
        match self {
            MemoUi::Window(w) => w.set_ctx_y(v),
        }
    }
    pub fn get_source_shown(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_source_shown(),
        }
    }
    pub fn get_has_selection(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_has_selection(),
        }
    }
    pub fn get_line_editing(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_line_editing(),
        }
    }
    pub fn get_line_has_selection(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_line_has_selection(),
        }
    }
    pub fn get_line_anchor(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.get_line_anchor(),
        }
    }
    pub fn get_line_cursor(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.get_line_cursor(),
        }
    }
    pub fn set_ctx_anchor(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_ctx_anchor(v),
        }
    }
    pub fn set_ctx_cursor(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_ctx_cursor(v),
        }
    }
    pub fn set_src_lines(&self, v: ModelRc<SharedString>) {
        match self {
            MemoUi::Window(w) => w.set_src_lines(v),
        }
    }
    pub fn get_editor_h(&self) -> f32 {
        match self {
            MemoUi::Window(w) => w.get_editor_h(),
        }
    }
    pub fn get_rows_h(&self) -> f32 {
        match self {
            MemoUi::Window(w) => w.get_rows_h(),
        }
    }
    pub fn set_deleted(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_deleted(v),
        }
    }
    pub fn set_menu_open(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_menu_open(v),
        }
    }
    pub fn invoke_focus_editor(&self) {
        match self {
            MemoUi::Window(w) => w.invoke_focus_editor(),
        }
    }
    pub fn invoke_select(&self, anchor: i32, cursor: i32) {
        match self {
            MemoUi::Window(w) => w.invoke_select(anchor, cursor),
        }
    }
    pub fn invoke_is_focused(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.invoke_is_focused(),
        }
    }
    pub fn invoke_focus_keys(&self) {
        match self {
            MemoUi::Window(w) => w.invoke_focus_keys(),
        }
    }
    pub fn invoke_cursor(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.invoke_cursor(),
        }
    }
    pub fn invoke_anchor(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.invoke_anchor(),
        }
    }
}
