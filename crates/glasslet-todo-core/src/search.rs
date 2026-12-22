//! Search over every list (TODO-DESIGN §8): open first, finished below.
//! Matching is Memo's search (substring → 초성 → typo-tolerant), weighted
//! title > tags > note. Filter words: `@list`, `#tag`, `!` (star),
//! `완료`/`done` (finished only), `지남`/`overdue` (overdue only). Old
//! finished tasks are found when `.done.json` files are loaded.

use std::collections::HashMap;

use glasslet_memo_core::search::{Prepared, find, find_prepared};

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
    let names: Vec<(String, String)> = store
        .lists
        .iter()
        .map(|e| (e.list.id.clone(), e.list.name.clone()))
        .collect();
    let mut f = Filter::default();
    let mut words = Vec::new();
    for w in query.split_whitespace() {
        if let Some(n) = w.strip_prefix('@').filter(|n| !n.is_empty()) {
            // An unknown list matches nothing.
            f.lists
                .push(match_list(n, &names).unwrap_or_else(|| "\u{0}".into()));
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

/// Each task's search text made ready once (lower case, 초성) and kept
/// between keystrokes by the app; an entry is made again when the task's
/// text changes (TODO-DESIGN §16: one search character < 16 ms).
#[derive(Default)]
pub struct Index {
    map: HashMap<String, Entry>,
}

struct Entry {
    sum: u64,
    title: Prepared,
    tags: Option<Prepared>,
    note: Option<Prepared>,
}

impl Index {
    fn entry(&mut self, t: &Task) -> &Entry {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&t.title, &t.tags, &t.note).hash(&mut h);
        let sum = h.finish();
        let stale = self.map.get(&t.id).is_none_or(|e| e.sum != sum);
        if stale {
            let e = Entry {
                sum,
                title: Prepared::new(&t.title),
                tags: (!t.tags.is_empty()).then(|| Prepared::new(&t.tags.join(" "))),
                note: (!t.note.is_empty()).then(|| Prepared::new(&t.note)),
            };
            self.map.insert(t.id.clone(), e);
        }
        &self.map[&t.id]
    }

    /// How many tasks are prepared.
    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

fn score(e: &Entry, text: &str) -> Option<i32> {
    if text.is_empty() {
        return Some(0);
    }
    let a = find_prepared(&e.title, text).map(|x| x.score * 3);
    let b = e
        .tags
        .as_ref()
        .and_then(|p| find_prepared(p, text))
        .map(|x| x.score * 2);
    let c = e
        .note
        .as_ref()
        .and_then(|p| find_prepared(p, text))
        .map(|x| x.score);
    [a, b, c].into_iter().flatten().max()
}

impl Store {
    #[must_use]
    pub fn search(&self, query: &str, now: i64) -> Vec<Hit> {
        self.search_in(query, now, &mut Index::default())
    }

    /// [`Store::search`] with prepared text kept in `index` (the app's).
    pub fn search_in(&self, query: &str, now: i64, index: &mut Index) -> Vec<Hit> {
        let f = filter(self, query);
        let mut hits = Vec::new();
        for (li, at, t) in self.all_tasks() {
            let lid = &self.lists[li].list.id;
            if (!f.lists.is_empty() && !f.lists.contains(lid))
                || (f.star && !t.star)
                || (f.done && !t.done)
                || (f.overdue && (t.done || !t.due.is_some_and(|d| d.overdue(now, &self.zone))))
                || !f
                    .tags
                    .iter()
                    .all(|q| t.tags.iter().any(|x| x.to_lowercase().starts_with(q)))
            {
                continue;
            }
            if let Some(s) = score(index.entry(t), &f.text) {
                hits.push(Hit {
                    row: Row { list: li, at },
                    score: s,
                    done: t.done,
                });
            }
        }
        // Repeat history rows: by title.
        if f.tags.is_empty() && !f.star && !f.overdue {
            for (li, e) in self.lists.iter().enumerate() {
                if !f.lists.is_empty() && !f.lists.contains(&e.list.id) {
                    continue;
                }
                for (i, h) in e
                    .done
                    .iter()
                    .flat_map(|d| d.data.history.iter().enumerate())
                {
                    let s = if f.text.is_empty() {
                        Some(0)
                    } else {
                        find(&h.title, &f.text).map(|x| x.score * 3)
                    };
                    if let Some(s) = s {
                        hits.push(Hit {
                            row: Row {
                                list: li,
                                at: At::History(i),
                            },
                            score: s,
                            done: true,
                        });
                    }
                }
            }
        }
        hits.sort_by(|a, b| a.done.cmp(&b.done).then(b.score.cmp(&a.score)));
        hits
    }
}
