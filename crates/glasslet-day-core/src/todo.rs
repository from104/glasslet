//! The Todo side Day shows (CONTRACT §3). Day's core does not depend on
//! Todo's: the app and the CLI pass a [`TodoSource`]. Until glasslet-todo-core
//! exists, [`NoTodo`] gives nothing (DAY-DESIGN §8, §26).

use glasslet_cal_core::Date;

/// A due task as Day shows it (CONTRACT §3, §10.6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueItem {
    pub id: String,
    pub title: String,
    pub due: Date,
    /// A floating wall time (CONTRACT §10.4).
    pub time: Option<(u8, u8)>,
    pub done: bool,
    /// `{id, name}` of the list.
    pub list: (String, String),
    pub tint: String,
    pub star: bool,
    pub recurring: bool,
}

pub trait TodoSource {
    /// Due tasks from `from` to `to` (both days included), finished ones too.
    fn due_between(&self, from: Date, to: Date) -> Vec<DueItem>;
    /// Marks the open occurrence done (`expect_due` must match, §10.3).
    ///
    /// # Errors
    ///
    /// When the task is unknown or the other side refuses the change.
    fn set_done(&self, id: &str, expect_due: Option<Date>, done: bool) -> Result<(), String>;
    /// Makes a task linked to an event ("할일로"); returns its id.
    ///
    /// # Errors
    ///
    /// When the task cannot be created.
    fn create(
        &self,
        title: &str,
        due: Date,
        time: Option<(u8, u8)>,
        link: &str,
    ) -> Result<String, String>;
    /// Tasks that link to `glasslet:day/<id>`.
    fn links_to(&self, day_id: &str) -> Vec<String>;
    fn available(&self) -> bool;
}

/// No Todo installed (yet).
pub struct NoTodo;

impl TodoSource for NoTodo {
    fn due_between(&self, _: Date, _: Date) -> Vec<DueItem> {
        Vec::new()
    }
    fn set_done(&self, _: &str, _: Option<Date>, _: bool) -> Result<(), String> {
        Err("Glasslet Todo is not installed".into())
    }
    fn create(&self, _: &str, _: Date, _: Option<(u8, u8)>, _: &str) -> Result<String, String> {
        Err("Glasslet Todo is not installed".into())
    }
    fn links_to(&self, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn available(&self) -> bool {
        false
    }
}
