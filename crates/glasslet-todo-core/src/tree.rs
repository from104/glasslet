//! Subtasks (TODO-DESIGN §4.1, GCAL-PARITY B.5) and list sort orders.
//!
//! Like Google Tasks: one level only, a subtask lives in its parent's list,
//! and its `order` key is compared with its siblings only. A `parent` that
//! names no top-level task of the same list is read as none (the task shows
//! at the top level), so a half-synced or older file never hides a task.

use std::cmp::Ordering;

use crate::model::{List, Task};
use crate::ops::Place;
use crate::order;
use crate::store::{At, Key, Store, WriteError};
use crate::views::Row;

/// The parent `t` really has in `l`: a top-level task of the same list.
pub fn parent_in<'a>(l: &'a List, t: &Task) -> Option<&'a str> {
    let p = t.parent.as_deref()?;
    let pt = l.items.iter().find(|x| x.id == p)?;
    (pt.parent.as_deref().is_none_or(|pp| !l.items.iter().any(|x| x.id == pp)) && pt.id != t.id).then_some(pt.id.as_str())
}

/// Items of `l` under `parent` (`None` = top level), sorted by hand order:
/// (id, key). `open_only` leaves out finished ones.
pub(crate) fn sibling_keys(l: &List, parent: Option<&str>, open_only: bool) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> =
        l.items.iter().filter(|t| (!open_only || !t.done) && parent_in(l, t) == parent).map(|t| (t.id.clone(), t.order.clone())).collect();
    v.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    v
}

/// The open subtasks of `id` in hand order (ids).
pub fn children(l: &List, id: &str) -> Vec<String> {
    sibling_keys(l, Some(id), true).into_iter().map(|x| x.0).collect()
}

/// A key for `place` among `keys`, numbering the siblings again when the
/// keys do not allow one (bad or equal keys). Leaves out `me`.
pub(crate) fn place_key(l: &mut List, parent: Option<&str>, me: &str, place: &Place) -> Result<String, WriteError> {
    let keys = sibling_keys(l, parent, false);
    if let Some(k) = key_in(&keys, me, place)? {
        return Ok(k);
    }
    let ids: Vec<String> = keys.iter().map(|k| k.0.clone()).filter(|id| id != me).collect();
    for (id, k) in ids.iter().zip(order::spread(ids.len())) {
        if let Some(t) = l.items.iter_mut().find(|t| &t.id == id) {
            t.order = k;
        }
    }
    Ok(key_in(&sibling_keys(l, parent, false), me, place)?.unwrap_or_default())
}

fn key_in(keys: &[(String, String)], me: &str, place: &Place) -> Result<Option<String>, WriteError> {
    let ks: Vec<&(String, String)> = keys.iter().filter(|(id, _)| id != me).collect();
    if ks.iter().any(|(_, k)| !order::valid(k)) {
        return Ok(None);
    }
    let pos = match place {
        Place::Top => 0,
        Place::Bottom => ks.len(),
        Place::Before(o) => ks.iter().position(|(id, _)| id == o).ok_or_else(|| WriteError::NotFound(o.clone()))?,
        Place::After(o) => ks.iter().position(|(id, _)| id == o).ok_or_else(|| WriteError::NotFound(o.clone()))? + 1,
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
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Mine, Sort::Date, Sort::Starred, Sort::Recent];

    pub fn parse(s: &str) -> Option<Sort> {
        match s {
            "mine" | "my" | "manual" | "order" => Some(Sort::Mine),
            "date" | "due" => Some(Sort::Date),
            "starred" | "star" => Some(Sort::Starred),
            "recent" | "new" | "created" => Some(Sort::Recent),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Sort::Mine => "mine",
            Sort::Date => "date",
            Sort::Starred => "starred",
            Sort::Recent => "recent",
        }
    }

    pub fn cmp(self, a: &Task, b: &Task) -> Ordering {
        let hand = || a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id));
        match self {
            Sort::Mine => hand(),
            Sort::Date => {
                let k = |t: &Task| (t.due.is_none(), t.due.map(|d| d.date), t.due.and_then(|d| d.time).is_none(), t.due.and_then(|d| d.time));
                k(a).cmp(&k(b)).then_with(hand)
            }
            Sort::Starred => b.star.cmp(&a.star).then_with(hand),
            Sort::Recent => b.created.cmp(&a.created).then_with(|| b.id.cmp(&a.id)),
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
    pub fn tree(&self, rows: &[Row], sort: Sort) -> Vec<TreeRow> {
        let task = |r: &Row| self.task_of(*r);
        let parent = |r: &Row| -> Option<String> {
            let t = task(r)?;
            let p = parent_in(&self.lists[r.list].list, t)?;
            rows.iter().any(|x| x.list == r.list && task(x).is_some_and(|y| y.id == p)).then(|| p.to_string())
        };
        let cmp = |a: &Row, b: &Row| match (task(a), task(b)) {
            (Some(x), Some(y)) => sort.cmp(x, y),
            _ => Ordering::Equal,
        };
        let mut tops: Vec<Row> = rows.iter().copied().filter(|r| parent(r).is_none()).collect();
        // Keep the lists in the order they came (the All view groups by list).
        if rows.windows(2).all(|w| w[0].list <= w[1].list) {
            tops.sort_by(|a, b| a.list.cmp(&b.list).then_with(|| cmp(a, b)));
        } else {
            tops.sort_by(cmp);
        }
        let mut out = Vec::with_capacity(rows.len());
        for t in tops {
            out.push(TreeRow { row: t, sub: false });
            let Some(id) = task(&t).map(|x| x.id.clone()) else { continue };
            let mut kids: Vec<Row> = rows.iter().copied().filter(|r| r.list == t.list && parent(r).as_deref() == Some(id.as_str())).collect();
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
    pub fn children_of(&self, id: &str) -> Vec<String> {
        match self.find(id) {
            Some((li, At::Open(_))) => children(&self.lists[li].list, id),
            _ => Vec::new(),
        }
    }

    /// Makes `id` a subtask of `parent` (`None`: top level) at `place`
    /// among its new siblings. Its own subtasks (one level only) follow it
    /// under the new parent, right after it, in their order.
    pub fn set_parent(&mut self, id: &str, parent: Option<&str>, place: Place, now: i64) -> Result<(), WriteError> {
        let id = self.resolve_loading(id)?;
        let parent = match parent {
            Some(p) => Some(self.resolve_loading(p)?),
            None => None,
        };
        self.write(now, &[&id], |s, tx| {
            let Some((li, At::Open(_))) = s.find(&id) else { return Err(WriteError::NotFound(id.clone())) };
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
                    return Err(WriteError::Usage("a subtask cannot have subtasks (one level, like Google Tasks)".into()));
                }
            }
            let stamp = s.stamp(now);
            let l = &mut s.lists[li].list;
            let kids = if parent.is_some() { sibling_keys(l, Some(&id), false).into_iter().map(|x| x.0).collect() } else { Vec::new() };
            let key = place_key(l, parent.as_deref(), &id, &place)?;
            let t = l.items.iter_mut().find(|t| t.id == id).ok_or_else(|| WriteError::NotFound(id.clone()))?;
            t.parent = parent.clone();
            t.order = key;
            t.updated = stamp.clone();
            let mut after = id.clone();
            for k in kids {
                let key = place_key(l, parent.as_deref(), &k, &Place::After(after.clone()))?;
                if let Some(t) = l.items.iter_mut().find(|t| t.id == k) {
                    t.parent = parent.clone();
                    t.order = key;
                    t.updated = stamp.clone();
                }
                after = k;
            }
            tx.touch(Key::List(l.id.clone()));
            Ok(())
        })
    }

    /// `Ctrl+]` / `]`: under the open top-level task above it, at the end.
    /// False (nothing written) when it is a subtask already or first.
    pub fn indent(&mut self, id: &str, now: i64) -> Result<bool, WriteError> {
        let id = self.resolve_loading(id)?;
        let Some((li, At::Open(_))) = self.find(&id) else { return Err(WriteError::NotFound(id)) };
        let l = &self.lists[li].list;
        if l.items.iter().find(|t| t.id == id).and_then(|t| parent_in(l, t)).is_some() {
            return Ok(false);
        }
        let tops = sibling_keys(l, None, true);
        let Some(pos) = tops.iter().position(|x| x.0 == id) else { return Ok(false) };
        let Some(above) = pos.checked_sub(1).map(|p| tops[p].0.clone()) else { return Ok(false) };
        self.set_parent(&id, Some(&above), Place::Bottom, now)?;
        Ok(true)
    }

    /// `Ctrl+[` / `[`: back to the top level, right after its parent.
    /// False when it is not a subtask.
    pub fn outdent(&mut self, id: &str, now: i64) -> Result<bool, WriteError> {
        let id = self.resolve_loading(id)?;
        let Some(p) = self.parent_of(&id) else { return Ok(false) };
        self.set_parent(&id, None, Place::After(p), now)?;
        Ok(true)
    }

    /// `Ctrl+↑↓`: one place up or down among its open siblings. False at
    /// the end (nothing written).
    pub fn move_step(&mut self, id: &str, up: bool, now: i64) -> Result<bool, WriteError> {
        let id = self.resolve_loading(id)?;
        let Some((li, At::Open(_))) = self.find(&id) else { return Err(WriteError::NotFound(id)) };
        let l = &self.lists[li].list;
        let p = l.items.iter().find(|t| t.id == id).and_then(|t| parent_in(l, t)).map(str::to_string);
        let sib = sibling_keys(l, p.as_deref(), true);
        let Some(pos) = sib.iter().position(|x| x.0 == id) else { return Ok(false) };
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
        self.reorder(&id, place, now)?;
        Ok(true)
    }
}
