//! Which lists the wide window shows (TODO-DESIGN §25): the ticked boxes
//! and the list that has the focus. Plain ids in list order, no UI.

/// The lists that are ticked (shown on the board), in order.
#[must_use]
pub fn ticked<'a>(order: &'a [String], hidden: &[String]) -> Vec<&'a String> {
    order.iter().filter(|id| !hidden.contains(id)).collect()
}

/// A box may be unticked only while another list stays ticked.
#[must_use]
pub fn can_untick(order: &[String], hidden: &[String], id: &str) -> bool {
    ticked(order, hidden).iter().any(|t| t.as_str() != id)
}

/// Where the focus goes when `cur` stops being shown (unticked, deleted):
/// the next ticked list to its right, else to its left, else the first
/// ticked one. `order` may already lack `cur` (a deleted list); `was` is
/// the place it had.
#[must_use]
pub fn focus_after(order: &[String], hidden: &[String], cur: &str, was: usize) -> Option<String> {
    let shown = |id: &String| !hidden.contains(id) && id != cur;
    let at = order
        .iter()
        .position(|id| id == cur)
        .unwrap_or(was.min(order.len()));
    let right = order.iter().skip(at).find(|id| shown(id));
    let left = order.iter().take(at).rev().find(|id| shown(id));
    right.or(left).cloned()
}

/// The boxes after a fix-up: at least one list ticked (the first one, or
/// `keep` when given and present), and only ids that still exist.
pub fn repair(order: &[String], hidden: &mut Vec<String>, keep: Option<&str>) {
    hidden.retain(|h| order.contains(h));
    if ticked(order, hidden).is_empty() {
        let pick = keep
            .filter(|k| order.iter().any(|o| o == k))
            .map(str::to_string)
            .or_else(|| order.first().cloned());
        if let Some(p) = pick {
            hidden.retain(|h| *h != p);
        }
    }
}
