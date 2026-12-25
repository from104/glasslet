//! A memo on screen: its own window on the desktop, or a frame in a board
//! window or in a phone's one window (beside or over the list). The app reaches a memo only through this, with the names
//! Slint gives `MemoWindow` (docs/MEMO-BOARD-FRAMES-PLAN.md step 2).

use crate::{
    BoardWindow, FrameCalls, FrameCard, ListWindow, MdLine, MemoOuts, MemoWindow, MenuEntry, Tint,
};
use slint::Model;
use slint::{ComponentHandle, ModelRc, SharedString};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub enum MemoUi {
    Window(MemoWindow),
    Frame(Frame),
}

/// A board's memos: the rows its frames are drawn from, and what each
/// frame's body last told (`MemoOuts`), by memo id. A hidden frame's row is
/// kept aside until its memo window goes, so saving it never sees an empty
/// memo.
#[derive(Clone)]
pub struct Frames {
    pub model: Rc<slint::VecModel<FrameCard>>,
    pub outs: Rc<RefCell<HashMap<i32, MemoOuts>>>,
    hidden: Rc<RefCell<HashMap<i32, FrameCard>>>,
}

impl Default for Frames {
    fn default() -> Self {
        Frames {
            model: Rc::new(slint::VecModel::default()),
            outs: Rc::default(),
            hidden: Rc::default(),
        }
    }
}

impl Frames {
    pub fn row_of(&self, id: i32) -> Option<usize> {
        self.model.iter().position(|c| c.id == id)
    }
    /// Above the board's other memos (a pinned one stays above: its z is
    /// lifted in board.slint).
    /// Another memo with the same z is drawn by its row order, so a tie is
    /// not "above" either.
    pub fn raise(&self, id: i32) {
        let Some(i) = self.row_of(id) else { return };
        let mut c = self.model.row_data(i).unwrap_or_default();
        let others = self
            .model
            .iter()
            .filter(|o| o.id != id)
            .map(|o| o.z)
            .fold(None, |m: Option<f32>, z| Some(m.map_or(z, |m| m.max(z))));
        if let Some(top) = others.filter(|top| *top >= c.z) {
            c.z = top + 1.0;
            self.model.set_row_data(i, c);
        }
    }
    /// A frame put aside (hidden, not forgotten) is drawn again.
    pub fn show(&self, id: i32) {
        if let Some(c) = self.hidden.borrow_mut().remove(&id) {
            self.model.push(c);
        }
    }
    /// A frame was just made: a command it got before it existed is sent
    /// again (next turn, when the frame can take it).
    pub fn born(&self, id: i32) {
        let Some(i) = self.row_of(id) else { return };
        let Some(c) = self.model.row_data(i) else {
            return;
        };
        if c.cmd.close || !c.cmd.focus.is_empty() || c.cmd.select {
            let me = self.clone();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(i) = me.row_of(id)
                    && let Some(mut c) = me.model.row_data(i)
                {
                    c.cmd.seq += 1;
                    me.model.set_row_data(i, c);
                }
            });
        }
    }
    /// The frame took its command: none is left to do.
    pub fn command_done(&self, id: i32) {
        if let Some(i) = self.row_of(id) {
            let mut c = self.model.row_data(i).unwrap_or_default();
            c.cmd.close = false;
            c.cmd.focus = SharedString::new();
            c.cmd.select = false;
            self.model.set_row_data(i, c);
        }
    }
}

/// The window a frame is drawn in: its board's, or on a phone the list's.
pub enum Host {
    Board(BoardWindow),
    List(ListWindow),
}

impl Host {
    pub fn window(&self) -> &slint::Window {
        match self {
            Host::Board(b) => b.window(),
            Host::List(l) => l.window(),
        }
    }
    /// The board it lies on (a phone's pane has no places to move it to).
    pub fn board(&self) -> Option<&BoardWindow> {
        match self {
            Host::Board(b) => Some(b),
            Host::List(_) => None,
        }
    }
    fn clone_strong(&self) -> Host {
        match self {
            Host::Board(b) => Host::Board(b.clone_strong()),
            Host::List(l) => Host::List(l.clone_strong()),
        }
    }
    fn as_weak(&self) -> HostWeak {
        match self {
            Host::Board(b) => HostWeak::Board(b.as_weak()),
            Host::List(l) => HostWeak::List(l.as_weak()),
        }
    }
}

pub enum HostWeak {
    Board(slint::Weak<BoardWindow>),
    List(slint::Weak<ListWindow>),
}

impl HostWeak {
    fn upgrade(&self) -> Option<Host> {
        match self {
            HostWeak::Board(b) => b.upgrade().map(Host::Board),
            HostWeak::List(l) => l.upgrade().map(Host::List),
        }
    }
}

/// One memo drawn in another window.
pub struct Frame {
    pub host: Host,
    pub frames: Frames,
    pub id: i32,
}

impl Frame {
    pub fn card(&self) -> FrameCard {
        match self
            .frames
            .row_of(self.id)
            .and_then(|i| self.frames.model.row_data(i))
        {
            Some(c) => c,
            None => self
                .frames
                .hidden
                .borrow()
                .get(&self.id)
                .cloned()
                .unwrap_or_default(),
        }
    }
    pub fn update(&self, f: impl FnOnce(&mut FrameCard)) {
        if let Some(i) = self.frames.row_of(self.id) {
            let mut c = self.frames.model.row_data(i).unwrap_or_default();
            f(&mut c);
            self.frames.model.set_row_data(i, c);
        } else if let Some(c) = self.frames.hidden.borrow_mut().get_mut(&self.id) {
            f(c);
        }
    }
    pub fn outs(&self) -> MemoOuts {
        self.frames
            .outs
            .borrow()
            .get(&self.id)
            .cloned()
            .unwrap_or_default()
    }
    /// A command for the frame: merged with one not yet taken this turn.
    fn command(&self, f: impl FnOnce(&mut crate::FrameCmd)) {
        self.update(|c| {
            f(&mut c.cmd);
            c.cmd.seq += 1;
        });
    }
}

pub enum MemoUiWeak {
    Window(slint::Weak<MemoWindow>),
    Frame(HostWeak, Frames, i32),
}

impl MemoUiWeak {
    pub fn upgrade(&self) -> Option<MemoUi> {
        match self {
            MemoUiWeak::Window(w) => w.upgrade().map(MemoUi::Window),
            MemoUiWeak::Frame(b, frames, id) => b
                .upgrade()
                .filter(|_| frames.row_of(*id).is_some())
                .map(|host| {
                    MemoUi::Frame(Frame {
                        host,
                        frames: frames.clone(),
                        id: *id,
                    })
                }),
        }
    }
}

impl MemoUi {
    pub fn clone_strong(&self) -> MemoUi {
        match self {
            MemoUi::Window(w) => MemoUi::Window(w.clone_strong()),
            MemoUi::Frame(f) => MemoUi::Frame(Frame {
                host: f.host.clone_strong(),
                frames: f.frames.clone(),
                id: f.id,
            }),
        }
    }
    /// Its own window (a desktop memo).
    pub fn memo_window(&self) -> Option<&MemoWindow> {
        match self {
            MemoUi::Window(w) => Some(w),
            MemoUi::Frame(_) => None,
        }
    }
    /// Every pop-up of it closes.
    pub fn close_popups(&self) {
        match self {
            MemoUi::Window(w) => w.invoke_close_popups(),
            MemoUi::Frame(f) => f.command(|c| c.close = true),
        }
    }
    /// On screen now.
    pub fn is_visible(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.window().is_visible(),
            MemoUi::Frame(f) => f.host.window().is_visible() && f.frames.row_of(f.id).is_some(),
        }
    }
    /// Its size, logical px.
    pub fn size(&self) -> (f32, f32) {
        match self {
            MemoUi::Window(w) => {
                let s = w.window().size().to_logical(w.window().scale_factor());
                (s.width, s.height)
            }
            MemoUi::Frame(f) => {
                if let Host::List(l) = &f.host {
                    let s = l.window().size().to_logical(l.window().scale_factor());
                    return (l.get_pane_w(), s.height);
                }
                let c = f.card();
                (c.w, c.h)
            }
        }
    }
    /// To the front, with the keys: its window, or its board and then the
    /// frame above the board's other memos.
    pub fn bring_to_front(&self) {
        match self {
            MemoUi::Window(w) => {
                w.window().set_minimized(false);
                crate::platform::native::focus(w.window());
            }
            MemoUi::Frame(f) => {
                f.host.window().set_minimized(false);
                crate::platform::native::focus(f.host.window());
                f.frames.raise(f.id);
                // The keys too, in its editor, as a window brought forward has them.
                f.command(|c| {
                    if c.focus.is_empty() {
                        c.focus = "editor".into();
                    }
                });
            }
        }
    }
    /// Its memo window is gone: a frame's kept state goes too.
    pub fn forget(&self) {
        if let MemoUi::Frame(f) = self {
            f.frames.hidden.borrow_mut().remove(&f.id);
            f.frames.outs.borrow_mut().remove(&f.id);
        }
    }
    pub fn hide(&self) -> Result<(), slint::PlatformError> {
        match self {
            MemoUi::Window(w) => w.hide(),
            // Off its board: its row goes, kept aside until forget.
            MemoUi::Frame(f) => {
                if let Some(i) = f.frames.row_of(f.id) {
                    let c = f.frames.model.remove(i);
                    f.frames.hidden.borrow_mut().insert(f.id, c);
                    // Its focus goes with it, and says nothing any more.
                    if let Host::List(l) = &f.host {
                        l.global::<FrameCalls>().set_has_keys(false);
                    }
                }
                Ok(())
            }
        }
    }
    pub fn as_weak(&self) -> MemoUiWeak {
        match self {
            MemoUi::Window(w) => MemoUiWeak::Window(w.as_weak()),
            MemoUi::Frame(f) => MemoUiWeak::Frame(f.host.as_weak(), f.frames.clone(), f.id),
        }
    }
    pub fn set_tint(&self, v: Tint) {
        match self {
            MemoUi::Window(w) => w.set_tint(v),
            MemoUi::Frame(f) => f.update(|c| c.tint = v),
        }
    }
    pub fn get_tint(&self) -> Tint {
        match self {
            MemoUi::Window(w) => w.get_tint(),
            MemoUi::Frame(f) => f.card().tint,
        }
    }
    pub fn set_tint_names(&self, v: ModelRc<SharedString>) {
        match self {
            MemoUi::Window(w) => w.set_tint_names(v),
            MemoUi::Frame(f) => match &f.host {
                Host::Board(b) => b.set_tint_names(v),
                Host::List(l) => l.set_tint_names(v),
            },
        }
    }
    pub fn set_tint_pick(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_tint_pick(v),
            MemoUi::Frame(f) => f.update(|c| c.tint_pick = v),
        }
    }
    pub fn set_motion(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_motion(v),
            MemoUi::Frame(f) => match &f.host {
                Host::Board(b) => b.set_motion(v),
                Host::List(l) => l.set_motion(v),
            },
        }
    }
    pub fn set_on_top(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_on_top(v),
            MemoUi::Frame(f) => f.update(|c| c.on_top = v),
        }
    }
    pub fn get_read_only(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_read_only(),
            MemoUi::Frame(f) => f.card().read_only,
        }
    }
    pub fn set_source(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_source(v),
            MemoUi::Frame(f) => f.update(|c| c.source = v),
        }
    }
    pub fn get_source(&self) -> SharedString {
        match self {
            MemoUi::Window(w) => w.get_source(),
            MemoUi::Frame(f) => f.card().source,
        }
    }
    pub fn set_memo_title(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_memo_title(v),
            MemoUi::Frame(f) => f.update(|c| c.memo_title = v),
        }
    }
    pub fn set_view_mode(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_view_mode(v),
            MemoUi::Frame(f) => f.update(|c| c.view_mode = v),
        }
    }
    pub fn get_view_mode(&self) -> SharedString {
        match self {
            MemoUi::Window(w) => w.get_view_mode(),
            MemoUi::Frame(f) => f.card().view_mode,
        }
    }
    pub fn set_rendered(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_rendered(v),
            MemoUi::Frame(f) => f.update(|c| c.rendered = v),
        }
    }
    pub fn set_lines(&self, v: ModelRc<MdLine>) {
        match self {
            MemoUi::Window(w) => w.set_lines(v),
            MemoUi::Frame(f) => f.update(|c| c.lines = v),
        }
    }
    pub fn get_lines(&self) -> ModelRc<MdLine> {
        match self {
            MemoUi::Window(w) => w.get_lines(),
            MemoUi::Frame(f) => f.card().lines,
        }
    }
    pub fn set_glow(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_glow(v),
            MemoUi::Frame(f) => f.update(|c| c.glow = v),
        }
    }
    pub fn set_outside_change(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_outside_change(v),
            MemoUi::Frame(f) => f.update(|c| c.outside_change = v),
        }
    }
    pub fn set_baskets(&self, v: ModelRc<MenuEntry>) {
        match self {
            MemoUi::Window(w) => w.set_baskets(v),
            MemoUi::Frame(f) => f.update(|c| c.baskets = v),
        }
    }
    pub fn set_in_board(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_in_board(v),
            MemoUi::Frame(f) => f.update(|c| c.in_board = v),
        }
    }
    pub fn set_remind_text(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_remind_text(v),
            MemoUi::Frame(f) => f.update(|c| c.remind_text = v),
        }
    }
    pub fn get_remind_text(&self) -> SharedString {
        match self {
            MemoUi::Window(w) => w.get_remind_text(),
            MemoUi::Frame(f) => f.card().remind_text,
        }
    }
    pub fn set_reminds(&self, v: ModelRc<MenuEntry>) {
        match self {
            MemoUi::Window(w) => w.set_reminds(v),
            MemoUi::Frame(f) => f.update(|c| c.reminds = v),
        }
    }
    pub fn set_notice(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_notice(v),
            MemoUi::Frame(f) => f.update(|c| c.notice = v),
        }
    }
    pub fn get_notice(&self) -> SharedString {
        match self {
            MemoUi::Window(w) => w.get_notice(),
            MemoUi::Frame(f) => f.card().notice,
        }
    }
    pub fn set_lock_stage(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_lock_stage(v),
            MemoUi::Frame(f) => f.update(|c| c.lock_stage = v),
        }
    }
    pub fn set_locked(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_locked(v),
            MemoUi::Frame(f) => f.update(|c| c.locked = v),
        }
    }
    pub fn set_read_only(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_read_only(v),
            MemoUi::Frame(f) => f.update(|c| c.read_only = v),
        }
    }
    /// The phone's own lock can open it.
    pub fn set_lock_bio(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_lock_bio(v),
            MemoUi::Frame(f) => f.update(|c| c.lock_bio = v),
        }
    }

    pub fn set_lock_can_cancel(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_lock_can_cancel(v),
            MemoUi::Frame(f) => f.update(|c| c.lock_can_cancel = v),
        }
    }
    pub fn set_lock_error(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_lock_error(v),
            MemoUi::Frame(f) => f.update(|c| c.lock_error = v),
        }
    }
    /// Stage 1: whose password ("" this memo's) and a line under it.
    pub fn set_lock_ask(&self, heading: SharedString, note: SharedString) {
        match self {
            MemoUi::Window(w) => {
                w.set_lock_heading(heading);
                w.set_lock_note(note);
            }
            MemoUi::Frame(f) => f.update(|c| {
                c.lock_heading = heading;
                c.lock_note = note;
            }),
        }
    }
    /// Stage 2: the first password (it comes with the recovery key).
    pub fn set_lock_first(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_lock_first(v),
            MemoUi::Frame(f) => f.update(|c| c.lock_first = v),
        }
    }
    /// Stage 5: the keys to lock with.
    pub fn set_lock_keys(&self, v: Vec<crate::LockKey>) {
        let m = slint::ModelRc::new(slint::VecModel::from(v));
        match self {
            MemoUi::Window(w) => w.set_lock_keys(m),
            MemoUi::Frame(f) => f.update(|c| c.lock_keys = m),
        }
    }
    pub fn set_recovery(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_recovery(v),
            MemoUi::Frame(f) => f.update(|c| c.recovery = v),
        }
    }
    pub fn get_locked(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_locked(),
            MemoUi::Frame(f) => f.card().locked,
        }
    }
    pub fn get_lock_stage(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.get_lock_stage(),
            MemoUi::Frame(f) => f.card().lock_stage,
        }
    }
    pub fn set_notice_ok(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_notice_ok(v),
            MemoUi::Frame(f) => f.update(|c| c.notice_ok = v),
        }
    }
    pub fn get_notice_ok(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_notice_ok(),
            MemoUi::Frame(f) => f.card().notice_ok,
        }
    }
    pub fn set_edit_line(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_edit_line(v),
            MemoUi::Frame(f) => f.update(|c| c.edit_line = v),
        }
    }
    pub fn get_edit_line(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.get_edit_line(),
            MemoUi::Frame(f) => f.card().edit_line,
        }
    }
    pub fn set_edit_text(&self, v: SharedString) {
        match self {
            MemoUi::Window(w) => w.set_edit_text(v),
            MemoUi::Frame(f) => f.update(|c| c.edit_text = v),
        }
    }
    pub fn set_edit_cursor(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_edit_cursor(v),
            MemoUi::Frame(f) => f.update(|c| c.edit_cursor = v),
        }
    }
    pub fn get_render_has_selection(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_render_has_selection(),
            MemoUi::Frame(f) => f.outs().render_has_selection,
        }
    }
    pub fn set_ctx_items(&self, v: ModelRc<MenuEntry>) {
        match self {
            MemoUi::Window(w) => w.set_ctx_items(v),
            MemoUi::Frame(f) => f.update(|c| c.ctx_items = v),
        }
    }
    pub fn set_ctx_open(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_ctx_open(v),
            MemoUi::Frame(f) => f.update(|c| c.ctx_open = v),
        }
    }
    pub fn set_ctx_x(&self, v: f32) {
        match self {
            MemoUi::Window(w) => w.set_ctx_x(v),
            MemoUi::Frame(f) => f.update(|c| c.ctx_x = v),
        }
    }
    pub fn set_ctx_y(&self, v: f32) {
        match self {
            MemoUi::Window(w) => w.set_ctx_y(v),
            MemoUi::Frame(f) => f.update(|c| c.ctx_y = v),
        }
    }
    pub fn get_source_shown(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_source_shown(),
            MemoUi::Frame(f) => f.outs().source_shown,
        }
    }
    pub fn get_has_selection(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_has_selection(),
            MemoUi::Frame(f) => f.outs().has_selection,
        }
    }
    pub fn get_line_editing(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_line_editing(),
            MemoUi::Frame(f) => f.outs().line_editing,
        }
    }
    pub fn get_line_has_selection(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_line_has_selection(),
            MemoUi::Frame(f) => f.outs().line_has_selection,
        }
    }
    pub fn get_line_anchor(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.get_line_anchor(),
            MemoUi::Frame(f) => f.outs().line_anchor,
        }
    }
    pub fn get_pressing(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_pressing(),
            MemoUi::Frame(f) => f.outs().pressing,
        }
    }
    /// Something in the memo's window has the keys, in a board the board
    /// itself or any of its memos.
    pub fn keys_taken(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_keys_taken(),
            MemoUi::Frame(f) => {
                let outs = f.frames.outs.borrow();
                f.host.board().is_some_and(BoardWindow::get_keys_taken)
                    || f.frames
                        .model
                        .iter()
                        .any(|c| outs.get(&c.id).is_some_and(|o| o.keys_taken))
            }
        }
    }
    pub fn get_typing(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.get_typing(),
            MemoUi::Frame(f) => f.outs().typing,
        }
    }
    pub fn get_line_cursor(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.get_line_cursor(),
            MemoUi::Frame(f) => f.outs().line_cursor,
        }
    }
    pub fn set_ctx_anchor(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_ctx_anchor(v),
            MemoUi::Frame(f) => f.update(|c| c.ctx_anchor = v),
        }
    }
    pub fn set_ctx_cursor(&self, v: i32) {
        match self {
            MemoUi::Window(w) => w.set_ctx_cursor(v),
            MemoUi::Frame(f) => f.update(|c| c.ctx_cursor = v),
        }
    }
    pub fn set_src_lines(&self, v: ModelRc<SharedString>) {
        match self {
            MemoUi::Window(w) => w.set_src_lines(v),
            MemoUi::Frame(f) => f.update(|c| c.src_lines = v),
        }
    }
    pub fn get_editor_h(&self) -> f32 {
        match self {
            MemoUi::Window(w) => w.get_editor_h(),
            MemoUi::Frame(f) => f.outs().editor_h,
        }
    }
    pub fn get_rows_h(&self) -> f32 {
        match self {
            MemoUi::Window(w) => w.get_rows_h(),
            MemoUi::Frame(f) => f.outs().rows_h,
        }
    }
    pub fn set_deleted(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_deleted(v),
            MemoUi::Frame(f) => f.update(|c| c.deleted = v),
        }
    }
    pub fn set_menu_open(&self, v: bool) {
        match self {
            MemoUi::Window(w) => w.set_menu_open(v),
            MemoUi::Frame(f) => f.update(|c| c.menu_open = v),
        }
    }
    pub fn invoke_focus_editor(&self) {
        match self {
            MemoUi::Window(w) => w.invoke_focus_editor(),
            MemoUi::Frame(f) => f.command(|c| c.focus = "editor".into()),
        }
    }
    pub fn invoke_select(&self, anchor: i32, cursor: i32) {
        match self {
            MemoUi::Window(w) => w.invoke_select(anchor, cursor),
            MemoUi::Frame(f) => f.command(|c| {
                c.select = true;
                c.anchor = anchor;
                c.cursor = cursor;
            }),
        }
    }
    pub fn invoke_is_focused(&self) -> bool {
        match self {
            MemoUi::Window(w) => w.invoke_is_focused(),
            MemoUi::Frame(f) => f.outs().focused,
        }
    }
    pub fn invoke_focus_keys(&self) {
        match self {
            MemoUi::Window(w) => w.invoke_focus_keys(),
            MemoUi::Frame(f) => f.command(|c| c.focus = "keys".into()),
        }
    }
    pub fn invoke_cursor(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.invoke_cursor(),
            MemoUi::Frame(f) => f.outs().cursor,
        }
    }
    pub fn invoke_anchor(&self) -> i32 {
        match self {
            MemoUi::Window(w) => w.invoke_anchor(),
            MemoUi::Frame(f) => f.outs().anchor,
        }
    }
}
