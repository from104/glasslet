//! The Suite's glass tints: one set of six for every app (기현님,
//! 2026-12-01), Memo's colours with the grey family as one "grey". The
//! colours live in `Tints` (glasslet-ui/ui/base.slint), in this order.

/// The tint names, in the order of `Tints.all`.
pub const TINTS: [&str; 6] = ["autumn", "forest", "azalea", "amethyst", "ocean", "grey"];

/// Calc's thirteen tints before the six, in their old order: a saved index
/// from then means the tint at that place here.
pub const OLD_CALC_TINTS: [&str; 13] = [
    "aurora",
    "ember",
    "lagoon",
    "dusk",
    "default",
    "azalea",
    "autumn",
    "forest",
    "ocean",
    "amethyst",
    "slate",
    "grey",
    "highcontrast",
];

/// A saved tint name as one of [`TINTS`]: a removed tint becomes the one
/// whose light paper it shared (slate and high contrast → grey). `None` for
/// a name no version knew.
#[must_use]
pub fn canonical(name: &str) -> Option<&'static str> {
    let to = match name {
        "slate" | "highcontrast" => "grey",
        "aurora" => "amethyst",
        "ember" => "autumn",
        "lagoon" | "default" => "forest",
        "dusk" => "ocean",
        n => n,
    };
    TINTS.iter().copied().find(|t| *t == to)
}

/// The place of a saved tint name in [`TINTS`].
#[must_use]
pub fn index(name: &str) -> Option<usize> {
    canonical(name).and_then(|c| TINTS.iter().position(|t| *t == c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_old_tint_has_a_place() {
        for n in OLD_CALC_TINTS {
            assert!(index(n).is_some(), "{n}");
        }
        assert_eq!(canonical("slate"), Some("grey"));
        assert_eq!(canonical("ocean"), Some("ocean"));
        assert_eq!(canonical("cork"), None);
    }
}
