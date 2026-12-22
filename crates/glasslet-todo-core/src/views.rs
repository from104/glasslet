//! The five views (TODO-DESIGN §3): computed, never stored, evaluated in
//! the store's zone at `now`.
//!
//! | view | what | groups and order |
//! |---|---|---|
//! | today | open, due by today's end | overdue → today; star first, timed by time, then hand order |
//! | upcoming | open, due after today | tomorrow · rest of this week · next week · by month |
//! | overdue | open, due before now | oldest first |
//! | done | finished tasks and repeat history | by finished day, newest first |
//! | all | every open task | by list, hand order |
//! | starred | open starred tasks | by list, hand order |

use std::cmp::Ordering;

use glasslet_cal_core::Date;

use crate::model::Task;
use crate::store::{At, Store};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Today,
    Upcoming,
    Overdue,
    Done,
    All,
    Starred,
}

impl View {
    #[must_use]
    pub fn parse(s: &str) -> Option<View> {
        match s {
            "today" => Some(View::Today),
            "upcoming" => Some(View::Upcoming),
            "overdue" => Some(View::Overdue),
            "done" => Some(View::Done),
            "all" => Some(View::All),
            "starred" | "star" => Some(View::Starred),
            _ => None,
        }
    }
}

/// A heading in a view (the app words it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Head {
    Overdue,
    Today,
    Tomorrow,
    /// The rest of this week after tomorrow.
    ThisWeek,
    NextWeek,
    /// Later, by month.
    Month(i32, u8),
    /// A list (its id).
    List(String),
    /// A day things were finished.
    Day(Date),
}

/// A row: a task or a history entry, by place in the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub list: usize,
    pub at: At,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub head: Head,
    pub rows: Vec<Row>,
}

/// Star first, timed by time, then hand order.
fn day_order(a: &Task, b: &Task) -> Ordering {
    let k = |t: &Task| {
        (
            !t.star,
            t.due.and_then(|d| d.time).is_none(),
            t.due.and_then(|d| d.time),
        )
    };
    k(a).cmp(&k(b))
        .then_with(|| a.order.cmp(&b.order))
        .then_with(|| a.id.cmp(&b.id))
}

fn open_tasks(store: &Store) -> impl Iterator<Item = (Row, &Task)> {
    store.lists.iter().enumerate().flat_map(|(li, e)| {
        e.list
            .items
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.done)
            .map(move |(i, t)| {
                (
                    Row {
                        list: li,
                        at: At::Open(i),
                    },
                    t,
                )
            })
    })
}

fn push(groups: &mut Vec<Group>, head: Head, row: Row) {
    match groups.iter_mut().find(|g| g.head == head) {
        Some(g) => g.rows.push(row),
        None => groups.push(Group {
            head,
            rows: vec![row],
        }),
    }
}

impl Store {
    #[must_use]
    pub fn task_of(&self, r: Row) -> Option<&Task> {
        self.task(r.list, r.at)
    }

    /// A view's groups. `week_start`: 0 = Monday … 6 = Sunday.
    #[must_use]
    pub fn view(&self, v: View, now: i64, week_start: u8) -> Vec<Group> {
        match v {
            View::Today => self.today_view(now),
            View::Upcoming => self.upcoming_view(now, week_start),
            View::Overdue => self.overdue_view(now),
            View::Done => self.done_view(),
            View::All => self.all_view(),
            View::Starred => self.starred_view(),
        }
    }

    fn sorted(&self, mut rows: Vec<Row>, f: impl Fn(&Task, &Task) -> Ordering) -> Vec<Row> {
        rows.sort_by(|a, b| match (self.task_of(*a), self.task_of(*b)) {
            (Some(x), Some(y)) => f(x, y),
            _ => Ordering::Equal,
        });
        rows
    }

    fn today_view(&self, now: i64) -> Vec<Group> {
        let today = self.zone.today(now);
        let (mut over, mut day) = (Vec::new(), Vec::new());
        for (r, t) in open_tasks(self) {
            let Some(d) = t.due else { continue };
            if d.overdue(now, &self.zone) {
                over.push(r);
            } else if d.date <= today {
                day.push(r);
            }
        }
        [(Head::Overdue, over), (Head::Today, day)]
            .into_iter()
            .filter(|(_, r)| !r.is_empty())
            .map(|(head, rows)| Group {
                head,
                rows: self.sorted(rows, day_order),
            })
            .collect()
    }

    fn upcoming_view(&self, now: i64, week_start: u8) -> Vec<Group> {
        let today = self.zone.today(now);
        let back = (i64::from(today.weekday()) - i64::from(week_start % 7)).rem_euclid(7);
        let next_week = today.add_days(7 - back);
        let after = next_week.add_days(7);
        let mut rows: Vec<(Row, &Task)> = open_tasks(self)
            .filter(|(_, t)| t.due.is_some_and(|d| d.date > today))
            .collect();
        rows.sort_by(|a, b| {
            a.1.due
                .map(|d| d.date)
                .cmp(&b.1.due.map(|d| d.date))
                .then_with(|| day_order(a.1, b.1))
        });
        let mut groups = Vec::new();
        for (r, t) in rows {
            let Some(d) = t.due else { continue };
            let head = if d.date == today.add_days(1) {
                Head::Tomorrow
            } else if d.date < next_week {
                Head::ThisWeek
            } else if d.date < after {
                Head::NextWeek
            } else {
                Head::Month(d.date.y, d.date.m)
            };
            push(&mut groups, head, r);
        }
        groups
    }

    fn overdue_view(&self, now: i64) -> Vec<Group> {
        let rows: Vec<Row> = open_tasks(self)
            .filter(|(_, t)| t.due.is_some_and(|d| d.overdue(now, &self.zone)))
            .map(|(r, _)| r)
            .collect();
        let rows = self.sorted(rows, |a, b| a.due.cmp(&b.due).then_with(|| day_order(a, b)));
        if rows.is_empty() {
            Vec::new()
        } else {
            vec![Group {
                head: Head::Overdue,
                rows,
            }]
        }
    }

    /// Finished tasks and history rows by the local day they were finished.
    /// Old ones show when `.done.json` files are loaded.
    fn done_view(&self) -> Vec<Group> {
        let mut rows: Vec<(i64, Row)> = Vec::new();
        for (li, e) in self.lists.iter().enumerate() {
            for (i, t) in e.list.items.iter().enumerate().filter(|(_, t)| t.done) {
                rows.push((
                    t.done_ms().unwrap_or(0),
                    Row {
                        list: li,
                        at: At::Open(i),
                    },
                ));
            }
            if let Some(d) = &e.done {
                for (i, t) in d.data.items.iter().enumerate() {
                    rows.push((
                        t.done_ms().unwrap_or(0),
                        Row {
                            list: li,
                            at: At::Done(i),
                        },
                    ));
                }
                for (i, h) in d.data.history.iter().enumerate() {
                    rows.push((
                        h.done_ms().unwrap_or(0),
                        Row {
                            list: li,
                            at: At::History(i),
                        },
                    ));
                }
            }
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        let mut groups = Vec::new();
        for (ms, r) in rows {
            push(&mut groups, Head::Day(self.zone.today(ms)), r);
        }
        groups
    }

    fn all_view(&self) -> Vec<Group> {
        self.lists
            .iter()
            .enumerate()
            .filter_map(|(li, e)| {
                let rows: Vec<Row> = e
                    .list
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| !t.done)
                    .map(|(i, _)| Row {
                        list: li,
                        at: At::Open(i),
                    })
                    .collect();
                (!rows.is_empty()).then(|| Group {
                    head: Head::List(e.list.id.clone()),
                    rows: self.sorted(rows, |a, b| {
                        a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id))
                    }),
                })
            })
            .collect()
    }

    fn starred_view(&self) -> Vec<Group> {
        self.lists
            .iter()
            .enumerate()
            .filter_map(|(li, e)| {
                let rows: Vec<Row> = e
                    .list
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| !t.done && t.star)
                    .map(|(i, _)| Row {
                        list: li,
                        at: At::Open(i),
                    })
                    .collect();
                (!rows.is_empty()).then(|| Group {
                    head: Head::List(e.list.id.clone()),
                    rows: self.sorted(rows, |a, b| {
                        a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id))
                    }),
                })
            })
            .collect()
    }

    /// One list's rows: open ones in hand order, then its finished ones
    /// (newest first; old ones when `.done.json` is loaded).
    #[must_use]
    pub fn list_rows(&self, list: &str) -> (Vec<Row>, Vec<Row>) {
        let Some(li) = self.list_index(list) else {
            return (Vec::new(), Vec::new());
        };
        let e = &self.lists[li];
        let open: Vec<Row> = e
            .list
            .items
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.done)
            .map(|(i, _)| Row {
                list: li,
                at: At::Open(i),
            })
            .collect();
        let open = self.sorted(open, |a, b| {
            a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id))
        });
        let mut done: Vec<(i64, Row)> = e
            .list
            .items
            .iter()
            .enumerate()
            .filter(|(_, t)| t.done)
            .map(|(i, t)| {
                (
                    t.done_ms().unwrap_or(0),
                    Row {
                        list: li,
                        at: At::Open(i),
                    },
                )
            })
            .collect();
        if let Some(d) = &e.done {
            done.extend(d.data.items.iter().enumerate().map(|(i, t)| {
                (
                    t.done_ms().unwrap_or(0),
                    Row {
                        list: li,
                        at: At::Done(i),
                    },
                )
            }));
            done.extend(d.data.history.iter().enumerate().map(|(i, h)| {
                (
                    h.done_ms().unwrap_or(0),
                    Row {
                        list: li,
                        at: At::History(i),
                    },
                )
            }));
        }
        done.sort_by_key(|r| std::cmp::Reverse(r.0));
        (open, done.into_iter().map(|r| r.1).collect())
    }

    /// Side bar numbers: (today incl. overdue, overdue).
    #[must_use]
    pub fn counts(&self, now: i64) -> (usize, usize) {
        let today = self.zone.today(now);
        let mut c = (0, 0);
        for (_, t) in open_tasks(self) {
            if let Some(d) = t.due {
                if d.date <= today || d.overdue(now, &self.zone) {
                    c.0 += 1;
                }
                if d.overdue(now, &self.zone) {
                    c.1 += 1;
                }
            }
        }
        c
    }
}
