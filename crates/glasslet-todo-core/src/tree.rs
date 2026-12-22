//! Subtasks (TODO-DESIGN §4.1, GCAL-PARITY B.5) and list sort orders.
//!
//! Like Google Tasks: one level only, a subtask lives in its parent's list,
//! and its `order` key is compared with its siblings only. A `parent` that
//! names no top-level task of the same list is read as none (the task shows
//! at the top level), so a half-synced or older file never hides a task.

use glasslet_num::{to_f32, to_int};
use std::cmp::Ordering;

use crate::model::{List, Task};
use crate::ops::Place;
use crate::order;
use crate::store::{At, Key, Store, WriteError};
use crate::views::Row;

/// The parent `t` really has in `l`: a top-level task of the same list.
#[must_use]
pub fn parent_in<'a>(l: &'a List, t: &Task) -> Option<&'a str> {
    let p = t.parent.as_deref()?;
    let pt = l.items.iter().find(|x| x.id == p)?;
    (pt.parent
        .as_deref()
        .is_none_or(|pp| !l.items.iter().any(|x| x.id == pp))
        && pt.id != t.id)
        .then_some(pt.id.as_str())
}

/// Items of `l` under `parent` (`None` = top level), sorted by hand order:
/// (id, key). `open_only` leaves out finished ones.
pub(crate) fn sibling_keys(
    l: &List,
    parent: Option<&str>,
    open_only: bool,
) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = l
        .items
        .iter()
        .filter(|t| (!open_only || !t.done) && parent_in(l, t) == parent)
        .map(|t| (t.id.clone(), t.order.clone()))
        .collect();
    v.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    v
}

/// The open subtasks of `id` in hand order (ids).
#[must_use]
pub fn children(l: &List, id: &str) -> Vec<String> {
    sibling_keys(l, Some(id), true)
        .into_iter()
        .map(|x| x.0)
        .collect()
}

/// A key for `place` among `keys`, numbering the siblings again when the
/// keys do not allow one (bad or equal keys). Leaves out `me`.
pub(crate) fn place_key(
    l: &mut List,
    parent: Option<&str>,
    me: &str,
    place: &Place,
) -> Result<String, WriteError> {
    let keys = sibling_keys(l, parent, false);
    if let Some(k) = key_in(&keys, me, place)? {
        return Ok(k);
    }
    let ids: Vec<String> = keys
        .iter()
        .map(|k| k.0.clone())
        .filter(|id| id != me)
        .collect();
    for (id, k) in ids.iter().zip(order::spread(ids.len())) {
        if let Some(t) = l.items.iter_mut().find(|t| &t.id == id) {
            t.order = k;
        }
    }
    Ok(key_in(&sibling_keys(l, parent, false), me, place)?.unwrap_or_default())
}

fn key_in(
    keys: &[(String, String)],
    me: &str,
    place: &Place,
) -> Result<Option<String>, WriteError> {
    let ks: Vec<&(String, String)> = keys.iter().filter(|(id, _)| id != me).collect();
    if ks.iter().any(|(_, k)| !order::valid(k)) {
        return Ok(None);
    }
    let pos = match place {
        Place::Top => 0,
        Place::Bottom => ks.len(),
        Place::Before(o) => ks
            .iter()
            .position(|(id, _)| id == o)
            .ok_or_else(|| WriteError::NotFound(o.clone()))?,
        Place::After(o) => {
            ks.iter()
                .position(|(id, _)| id == o)
                .ok_or_else(|| WriteError::NotFound(o.clone()))?
                + 1
        }
    };
    let lo = pos.checked_sub(1).map(|p| ks[p].1.as_str());
    let hi = ks.get(pos).map(|x| x.1.as_str());
    if let (Some(l), Some(h)) = (lo, hi)
        && l >= h
    {
        return Ok(None);
    }
    Ok(Some(order::between(lo, hi)))
}

/// How a list's open tasks are sorted (Google Tasks' list menu, T9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Sort {
    /// Hand order (drag, `Ctrl+↑↓`).
    #[default]
    Mine,
    /// By due, no due last.
    Date,
    /// Starred first, then hand order.
    Starred,
    /// Newest made first.
    Recent,
    /// By title, A to Z (case ignored), then hand order.
    Title,
}

impl Sort {
    pub const ALL: [Sort; 5] = [
        Sort::Mine,
        Sort::Date,
        Sort::Starred,
        Sort::Recent,
        Sort::Title,
    ];

    #[must_use]
    pub fn parse(s: &str) -> Option<Sort> {
        match s {
            "mine" | "my" | "manual" | "order" => Some(Sort::Mine),
            "date" | "due" => Some(Sort::Date),
            "starred" | "star" => Some(Sort::Starred),
            "recent" | "new" | "created" => Some(Sort::Recent),
            "title" | "name" | "abc" => Some(Sort::Title),
            _ => None,
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Sort::Mine => "mine",
            Sort::Date => "date",
            Sort::Starred => "starred",
            Sort::Recent => "recent",
            Sort::Title => "title",
        }
    }

    #[must_use]
    pub fn cmp(self, a: &Task, b: &Task) -> Ordering {
        let hand = || a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id));
        match self {
            Sort::Mine => hand(),
            Sort::Date => {
                let k = |t: &Task| {
                    (
                        t.due.is_none(),
                        t.due.map(|d| d.date),
                        t.due.and_then(|d| d.time).is_none(),
                        t.due.and_then(|d| d.time),
                    )
                };
                k(a).cmp(&k(b)).then_with(hand)
            }
            Sort::Starred => b.star.cmp(&a.star).then_with(hand),
            Sort::Title => a
                .title
                .trim()
                .to_lowercase()
                .cmp(&b.title.trim().to_lowercase())
                .then_with(hand),
            // As instants: stamps carry the offset of the PC that wrote them (agy review #18).
            Sort::Recent => crate::model::ms_of(Some(&b.created))
                .cmp(&crate::model::ms_of(Some(&a.created)))
                .then_with(|| b.created.cmp(&a.created))
                .then_with(|| b.id.cmp(&a.id)),
        }
    }
}

/// A row of a list shown as a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub row: Row,
    /// A subtask (drawn indented).
    pub sub: bool,
}

impl Store {
    /// `rows` (open rows of any lists) as trees: each top-level task, then
    /// its subtasks that are among `rows`. A subtask whose parent is not
    /// among `rows` shows at the top level. Both levels sorted by `sort`.
    #[must_use]
    pub fn tree(&self, rows: &[Row], sort: Sort) -> Vec<TreeRow> {
        let task = |r: &Row| self.task_of(*r);
        let parent = |r: &Row| -> Option<String> {
            let t = task(r)?;
            let p = parent_in(&self.lists[r.list].list, t)?;
            rows.iter()
                .any(|x| x.list == r.list && task(x).is_some_and(|y| y.id == p))
                .then(|| p.to_string())
        };
        let cmp = |a: &Row, b: &Row| match (task(a), task(b)) {
            (Some(x), Some(y)) => sort.cmp(x, y),
            _ => Ordering::Equal,
        };
        let mut tops: Vec<Row> = rows
            .iter()
            .copied()
            .filter(|r| parent(r).is_none())
            .collect();
        // Keep the lists in the order they came (the All view groups by list).
        if rows.windows(2).all(|w| w[0].list <= w[1].list) {
            tops.sort_by(|a, b| a.list.cmp(&b.list).then_with(|| cmp(a, b)));
        } else {
            tops.sort_by(cmp);
        }
        let mut out = Vec::with_capacity(rows.len());
        for t in tops {
            out.push(TreeRow { row: t, sub: false });
            let Some(id) = task(&t).map(|x| x.id.clone()) else {
                continue;
            };
            let mut kids: Vec<Row> = rows
                .iter()
                .copied()
                .filter(|r| r.list == t.list && parent(r).as_deref() == Some(id.as_str()))
                .collect();
            kids.sort_by(cmp);
            out.extend(kids.into_iter().map(|row| TreeRow { row, sub: true }));
        }
        out
    }

    /// The parent a task really has (see [`parent_in`]).
    pub fn parent_of(&self, id: &str) -> Option<String> {
        let (li, at) = self.find(id)?;
        let t = self.task(li, at)?;
        parent_in(&self.lists[li].list, t).map(str::to_string)
    }

    /// Open subtasks of a task, in hand order.
    #[must_use]
    pub fn children_of(&self, id: &str) -> Vec<String> {
        match self.find(id) {
            Some((li, At::Open(_))) => children(&self.lists[li].list, id),
            _ => Vec::new(),
        }
    }

    /// Makes `id` a subtask of `parent` (`None`: top level) at `place`
    /// among its new siblings. Its own subtasks (one level only) follow it
    /// under the new parent, right after it, in their order.
    ///
    /// # Errors
    ///
    /// `Usage` when `parent` is in another list or is the task itself, `NotFound` or `Ambiguous` for an unknown or unclear id; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn set_parent(
        &mut self,
        id: &str,
        parent: Option<&str>,
        place: &Place,
        now: i64,
    ) -> Result<(), WriteError> {
        let id = self.resolve_loading(id)?;
        let parent = match parent {
            Some(p) => Some(self.resolve_loading(p)?),
            None => None,
        };
        self.write(now, &[&id], |s, tx| {
            let Some((li, At::Open(_))) = s.find(&id) else {
                return Err(WriteError::NotFound(id.clone()));
            };
            s.writable(li)?;
            if let Some(p) = &parent {
                let pl = &s.lists[li].list;
                let Some(pt) = pl.items.iter().find(|t| &t.id == p) else {
                    return Err(WriteError::Usage(format!("{p} is not in the same list")));
                };
                if *p == id {
                    return Err(WriteError::Usage("a task cannot be its own subtask".into()));
                }
                if parent_in(pl, pt).is_some() {
                    return Err(WriteError::Usage(
                        "a subtask cannot have subtasks (one level, like Google Tasks)".into(),
                    ));
                }
                if pt.done {
                    return Err(WriteError::Usage(format!(
                        "{p} is finished; a finished task takes no subtasks"
                    )));
                }
            }
            let stamp = s.stamp(now);
            let l = &mut s.lists[li].list;
            let kids = if parent.is_some() {
                sibling_keys(l, Some(&id), false)
                    .into_iter()
                    .map(|x| x.0)
                    .collect()
            } else {
                Vec::new()
            };
            let key = place_key(l, parent.as_deref(), &id, place)?;
            let t = l
                .items
                .iter_mut()
                .find(|t| t.id == id)
                .ok_or_else(|| WriteError::NotFound(id.clone()))?;
            t.parent.clone_from(&parent);
            t.order = key;
            t.updated.clone_from(&stamp);
            let mut after = id.clone();
            for k in kids {
                let key = place_key(l, parent.as_deref(), &k, &Place::After(after.clone()))?;
                if let Some(t) = l.items.iter_mut().find(|t| t.id == k) {
                    t.parent.clone_from(&parent);
                    t.order = key;
                    t.updated.clone_from(&stamp);
                }
                after = k;
            }
            tx.touch(Key::List(l.id.clone()));
            Ok(())
        })
    }

    /// `Ctrl+]` / `]`: under the open top-level task above it, at the end.
    /// False (nothing written) when it is a subtask already or first.
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn indent(&mut self, id: &str, now: i64) -> Result<bool, WriteError> {
        let id = self.resolve_loading(id)?;
        let Some((li, At::Open(_))) = self.find(&id) else {
            return Err(WriteError::NotFound(id));
        };
        let l = &self.lists[li].list;
        if l.items
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| parent_in(l, t))
            .is_some()
        {
            return Ok(false);
        }
        let tops = sibling_keys(l, None, true);
        let Some(pos) = tops.iter().position(|x| x.0 == id) else {
            return Ok(false);
        };
        let Some(above) = pos.checked_sub(1).map(|p| tops[p].0.clone()) else {
            return Ok(false);
        };
        self.set_parent(&id, Some(&above), &Place::Bottom, now)?;
        Ok(true)
    }

    /// `Ctrl+[` / `[`: back to the top level, right after its parent.
    /// False when it is not a subtask.
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn outdent(&mut self, id: &str, now: i64) -> Result<bool, WriteError> {
        let id = self.resolve_loading(id)?;
        let Some(p) = self.parent_of(&id) else {
            return Ok(false);
        };
        self.set_parent(&id, None, &Place::After(p), now)?;
        Ok(true)
    }

    /// `Ctrl+↑↓`: one place up or down among its open siblings. False at
    /// the end (nothing written).
    ///
    /// # Errors
    ///
    /// `NotFound` or `Ambiguous` when `id` names no task or several, `ReadOnly` when its list is read-only; `Busy`, `Changed` or `Io` when the file cannot be written.
    pub fn move_step(&mut self, id: &str, up: bool, now: i64) -> Result<bool, WriteError> {
        let id = self.resolve_loading(id)?;
        let Some((li, At::Open(_))) = self.find(&id) else {
            return Err(WriteError::NotFound(id));
        };
        let l = &self.lists[li].list;
        let p = l
            .items
            .iter()
            .find(|t| t.id == id)
            .and_then(|t| parent_in(l, t))
            .map(str::to_string);
        let sib = sibling_keys(l, p.as_deref(), true);
        let Some(pos) = sib.iter().position(|x| x.0 == id) else {
            return Ok(false);
        };
        let place = if up {
            match pos.checked_sub(1) {
                Some(q) => Place::Before(sib[q].0.clone()),
                None => return Ok(false),
            }
        } else {
            match sib.get(pos + 1) {
                Some(n) => Place::After(n.0.clone()),
                None => return Ok(false),
            }
        };
        self.reorder(&id, &place, now)?;
        Ok(true)
    }
}

/// A row as shown, for [`drop_target`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub id: String,
    /// Its parent as shown (`None`: top level).
    pub parent: Option<String>,
}

/// How far right (or left) a drag must go to make (or undo) a subtask: past
/// a hand's tremor, like Memo's drag start (TODO-DESIGN §10.2).
pub const INDENT_PX: f32 = 24.0;

/// Where a dragged task lands (Google Tasks' drag, T5). `rows`: the open
/// rows as shown, the dragged one among them; `slot`: the gap it is over,
/// counted among the rows without it and its subtasks (0 = above the
/// first); `dx`: how far it went right (negative: left). Returns the new
/// parent and the place among the new siblings, or `None` when it would
/// land where it is.
#[must_use]
pub fn drop_target(
    rows: &[Shown],
    dragged: &str,
    slot: usize,
    dx: f32,
) -> Option<(Option<String>, Place)> {
    let has_kids = rows.iter().any(|r| r.parent.as_deref() == Some(dragged));
    let me = rows.iter().find(|r| r.id == dragged)?;
    let rest: Vec<&Shown> = rows
        .iter()
        .filter(|r| r.id != dragged && r.parent.as_deref() != Some(dragged))
        .collect();
    let slot = slot.min(rest.len());
    let above = slot.checked_sub(1).map(|i| rest[i]);
    let below = rest.get(slot).copied();
    let top_of = |r: &Shown| r.parent.clone().unwrap_or_else(|| r.id.clone());
    // The parent the gap sits in: between subtasks, or right after the last.
    let gap_parent = match (above, below) {
        (_, Some(b)) if b.parent.is_some() => b.parent.clone(),
        (Some(a), _) if a.parent.is_some() => a.parent.clone(),
        _ => None,
    };
    let want_sub = if dx > INDENT_PX {
        above.is_some()
    } else if dx < -INDENT_PX {
        false
    } else {
        gap_parent.is_some()
    };
    let target = if want_sub && !has_kids {
        let a = above?;
        let p = gap_parent
            .clone()
            .filter(|_| dx <= INDENT_PX)
            .unwrap_or_else(|| top_of(a));
        let place = match (above, below) {
            (_, Some(b)) if b.parent.as_deref() == Some(p.as_str()) => Place::Before(b.id.clone()),
            (Some(a), _) if a.parent.as_deref() == Some(p.as_str()) => Place::After(a.id.clone()),
            _ => Place::Top,
        };
        (Some(p), place)
    } else {
        match above {
            None => (None, Place::Top),
            Some(a) => (None, Place::After(top_of(a))),
        }
    };
    // Where it is already: nothing to do.
    let now_above = {
        let i = rows.iter().position(|r| r.id == dragged)?;
        rows[..i]
            .iter()
            .rev()
            .find(|r| r.parent == me.parent && r.parent.as_deref() != Some(dragged))
            .map(|r| r.id.clone())
    };
    let same_place = match &target.1 {
        Place::Top => now_above.is_none(),
        Place::After(x) => now_above.as_deref() == Some(x.as_str()),
        Place::Before(x) => rows
            .iter()
            .skip_while(|r| r.id != dragged)
            .skip(1)
            .find(|r| r.parent == me.parent)
            .is_some_and(|r| r.id == *x),
        Place::Bottom => false,
    };
    (target.0 != me.parent || !same_place).then_some(target)
}

/// The board's column under a dragged task (TODO-DESIGN §24): the task was
/// in column `from` of `n`, each `stride` wide, and went `dx` sideways.
/// Its middle decides, so a short sideways tremor stays in its column.
#[must_use]
pub fn column_at(from: usize, dx: f32, stride: f32, n: usize) -> usize {
    if n == 0 || stride <= 0.0 {
        return 0;
    }
    let mid = (to_f32(from) + 0.5) * stride + dx;
    to_int::<usize>((mid / stride).floor().max(0.0)).min(n - 1)
}

/// Where a task dragged in from another list lands (TODO-DESIGN §24): a
/// top-level task there, in the gap whose top-level rows' middles are above
/// `centre`. `rows`: that list's open rows as shown with their y and
/// height. Returns the place among its top-level tasks and the y of the
/// drop line (under the subtasks of the task it follows).
pub fn cross_drop(rows: &[(Shown, f32, f32)], centre: f32) -> (Place, f32) {
    let tops: Vec<&(Shown, f32, f32)> = rows.iter().filter(|r| r.0.parent.is_none()).collect();
    let above: Vec<&&(Shown, f32, f32)> =
        tops.iter().filter(|r| r.1 + r.2 / 2.0 < centre).collect();
    match above.last() {
        None => (Place::Top, rows.first().map_or(4.0, |r| r.1)),
        Some(prev) => {
            let id = &prev.0.id;
            let end = rows
                .iter()
                .filter(|r| r.0.id == *id || r.0.parent.as_deref() == Some(id.as_str()))
                .map(|r| r.1 + r.2)
                .fold(prev.1 + prev.2, f32::max);
            (Place::After(id.clone()), end)
        }
    }
}
