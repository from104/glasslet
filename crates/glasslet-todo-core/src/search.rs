//! Search over every list (TODO-DESIGN §8): open first, finished below.
//! Matching is Memo's search (substring → 초성 → typo-tolerant), weighted
//! title > tags > note. Filter words: `@list`, `#tag`, `!` (star),
//! `완료`/`done` (finished only), `지남`/`overdue` (overdue only). Old
//! finished tasks are found when `.done.json` files are loaded.

use glasslet_memo_core::search::find;

use crate::model::Task;
use crate::quick::match_list;
use crate::store::{At, Store};
use crate::views::Row;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub row: Row,
    pub score: i32,
    pub done: bool,
}

#[derive(Default)]
struct Filter {
    lists: Vec<String>,
    tags: Vec<String>,
    star: bool,
    done: bool,
    overdue: bool,
    text: String,
}

fn filter(store: &Store, query: &str) -> Filter {
    let names: Vec<(String, String)> = store.lists.iter().map(|e| (e.list.id.clone(), e.list.name.clone())).collect();
    let mut f = Filter::default();
    let mut words = Vec::new();
    for w in query.split_whitespace() {
        if let Some(n) = w.strip_prefix('@').filter(|n| !n.is_empty()) {
            // An unknown list matches nothing.
            f.lists.push(match_list(n, &names).unwrap_or_else(|| "\u{0}".into()));
        } else if let Some(t) = w.strip_prefix('#').filter(|n| !n.is_empty()) {
            f.tags.push(t.to_lowercase());
        } else if w == "!" {
            f.star = true;
        } else if w == "완료" || w.eq_ignore_ascii_case("done") {
            f.done = true;
        } else if w == "지남" || w.eq_ignore_ascii_case("overdue") {
            f.overdue = true;
        } else {
            words.push(w);
        }
    }
    f.text = words.join(" ");
    f
}

fn score(t: &Task, text: &str) -> Option<i32> {
    if text.is_empty() {
        return Some(0);
    }
    let a = find(&t.title, text).map(|x| x.score * 3);
    let b = if t.tags.is_empty() { None } else { find(&t.tags.join(" "), text).map(|x| x.score * 2) };
    let c = if t.note.is_empty() { None } else { find(&t.note, text).map(|x| x.score) };
    [a, b, c].into_iter().flatten().max()
}

impl Store {
    pub fn search(&self, query: &str, now: i64) -> Vec<Hit> {
        let f = filter(self, query);
        let mut hits = Vec::new();
        for (li, at, t) in self.all_tasks() {
            let lid = &self.lists[li].list.id;
            if (!f.lists.is_empty() && !f.lists.contains(lid))
                || (f.star && !t.star)
                || (f.done && !t.done)
                || (f.overdue && (t.done || !t.due.is_some_and(|d| d.overdue(now, &self.zone))))
                || !f.tags.iter().all(|q| t.tags.iter().any(|x| x.to_lowercase().starts_with(q)))
            {
                continue;
            }
            if let Some(s) = score(t, &f.text) {
                hits.push(Hit { row: Row { list: li, at }, score: s, done: t.done });
            }
        }
        // Repeat history rows: by title.
        if f.tags.is_empty() && !f.star && !f.overdue {
            for (li, e) in self.lists.iter().enumerate() {
                if !f.lists.is_empty() && !f.lists.contains(&e.list.id) {
                    continue;
                }
                for (i, h) in e.done.iter().flat_map(|d| d.data.history.iter().enumerate()) {
                    let s = if f.text.is_empty() { Some(0) } else { find(&h.title, &f.text).map(|x| x.score * 3) };
                    if let Some(s) = s {
                        hits.push(Hit { row: Row { list: li, at: At::History(i) }, score: s, done: true });
                    }
                }
            }
        }
        hits.sort_by(|a, b| a.done.cmp(&b.done).then(b.score.cmp(&a.score)));
        hits
    }
}
