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

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn the_last_box_stays() {
        let o = v(&["a", "b", "c"]);
        assert!(can_untick(&o, &v(&["b"]), "a"));
        assert!(!can_untick(&o, &v(&["b", "c"]), "a"));
        // An unticked list's box can always be ticked again (not an untick).
        assert!(can_untick(&o, &v(&[]), "c"));
    }

    #[test]
    fn focus_goes_right_then_left() {
        let o = v(&["a", "b", "c", "d"]);
        assert_eq!(focus_after(&o, &v(&[]), "b", 0).as_deref(), Some("c"));
        assert_eq!(focus_after(&o, &v(&["c"]), "b", 0).as_deref(), Some("d"));
        assert_eq!(
            focus_after(&o, &v(&["c", "d"]), "b", 0).as_deref(),
            Some("a")
        );
        assert_eq!(focus_after(&o, &v(&["a", "c", "d"]), "b", 0), None);
        // A deleted list: its old place.
        let gone = v(&["a", "c", "d"]);
        assert_eq!(focus_after(&gone, &v(&[]), "b", 1).as_deref(), Some("c"));
        assert_eq!(
            focus_after(&gone, &v(&["c", "d"]), "b", 1).as_deref(),
            Some("a")
        );
        assert_eq!(
            focus_after(&v(&["a"]), &v(&[]), "z", 9).as_deref(),
            Some("a")
        );
    }

    #[test]
    fn repair_keeps_one() {
        let o = v(&["a", "b"]);
        let mut h = v(&["a", "b", "gone"]);
        repair(&o, &mut h, Some("b"));
        assert_eq!(h, v(&["a"]));
        let mut h = v(&["a", "b"]);
        repair(&o, &mut h, None);
        assert_eq!(h, v(&["b"]));
        let mut h = v(&["a"]);
        repair(&o, &mut h, None);
        assert_eq!(h, v(&["a"]));
    }
}
