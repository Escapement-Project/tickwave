//! The design system's colour roles, from the site's copy of its tokens (site/tokens.css, which
//! the design job checks against the site repository): each role's day value, from `:root`, and
//! its night value, from the block that follows the reader's system into night.

use std::collections::BTreeMap;
use std::sync::LazyLock;

const TOKENS: &str = include_str!("../../../site/tokens.css");

/// The block a reader's system in night takes, as tokens.css opens it.
const NIGHT_BLOCK: &str = "@media (prefers-color-scheme: dark) {";

/// A role's value by day and by night, `#rrggbb` each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pair {
    pub day: String,
    pub night: String,
}

/// Every colour role tokens.css gives as `#rrggbb` in both faces, by its name without `--`.
static ROLES: LazyLock<BTreeMap<String, Pair>> = LazyLock::new(|| roles(TOKENS));

/// The `--name: #rrggbb;` declarations of the first block that opens after `from`, in order.
fn block(css: &str, from: usize) -> BTreeMap<String, String> {
    let rest = &css[from..];
    let Some(open) = rest.find('{') else {
        return BTreeMap::new();
    };
    let body = &rest[open + 1..];
    let body = &body[..body.find('}').unwrap_or(body.len())];
    (body.split(';'))
        .filter_map(|d| {
            let (name, value) = d.trim().split_once(':')?;
            let (name, value) = (name.trim().strip_prefix("--")?, value.trim());
            let hex = value.strip_prefix('#')?;
            (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
                .then(|| (name.to_owned(), value.to_ascii_lowercase()))
        })
        .collect()
}

/// Each role in both `:root` and the night block of `css`.
fn roles(css: &str) -> BTreeMap<String, Pair> {
    let day = css
        .find(":root {")
        .map_or_else(BTreeMap::new, |at| block(css, at));
    let night = match css.find(NIGHT_BLOCK) {
        Some(at) => block(css, at + NIGHT_BLOCK.len()),
        None => BTreeMap::new(),
    };
    (day.into_iter())
        .filter_map(|(name, d)| {
            let n = night.get(&name)?.clone();
            Some((name, Pair { day: d, night: n }))
        })
        .collect()
}

/// Role `name`'s pair; None for a name tokens.css doesn't give in both faces.
pub(crate) fn role(name: &str) -> Option<&'static Pair> {
    ROLES.get(name)
}

/// The numbers of `:root`'s declaration of `name`, `--dash-overlay-2` say, in `css`: a line
/// pattern's dash and gap lengths. None where it declares none, or one that isn't numbers.
fn numbers(css: &str, name: &str) -> Option<Vec<f64>> {
    let body = &css[css.find(":root {")?..];
    let body = &body[..body.find('}')?];
    let value = (body.split(';')).find_map(|d| {
        let (n, v) = d.trim().split_once(':')?;
        (n.trim() == name).then_some(v)
    })?;
    (value.split_whitespace())
        .map(|x| x.parse().ok())
        .collect::<Option<Vec<f64>>>()
        .filter(|v| !v.is_empty())
}

/// Line pattern `name`'s numbers, in px at a 2 px line, as tokens.css gives them.
pub(crate) fn pattern(name: &str) -> Option<Vec<f64>> {
    numbers(TOKENS, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_roles_a_render_draws_with_have_both_faces() {
        for name in crate::scene::ROLES.into_iter().chain(["series-verge"]) {
            let pair = role(name).unwrap_or_else(|| panic!("{name}"));
            // What went wrong is marked in one red by day and by night, and what stands out in one orange.
            assert_eq!(pair.day == pair.night, name.ends_with("-fill"), "{name}");
        }
        assert_eq!(role("ink").unwrap().day, "#11171d");
        assert_eq!(role("ink").unwrap().night, "#e6ebee");
    }

    #[test]
    fn a_role_without_a_night_value_is_none() {
        let css = ":root {\n  --a: #000000;\n  --b: #111111;\n}\n@media (prefers-color-scheme: dark) {\n  :root:not([x]) {\n    --a: #ffffff;\n  }\n}\n";
        assert_eq!(role_in(css, "a").map(|p| p.night), Some("#ffffff".into()));
        assert_eq!(role_in(css, "b"), None);
    }

    #[test]
    fn the_readers_contrast_setting_changes_no_role_a_render_draws_with() {
        let at = TOKENS
            .find("@media (prefers-contrast: more)")
            .expect("a contrast block");
        let block = &TOKENS[at..];
        for name in crate::scene::ROLES {
            assert!(!block.contains(&format!("--{name}:")), "{name}");
        }
        assert!(!block.contains("--series-"), "a series");
        // The block names roles, so the check reads it: a code colour.
        assert!(block.contains("--code-keyword:"));
    }

    #[test]
    fn a_line_pattern_is_its_numbers() {
        assert_eq!(pattern("--dash-overlay-2"), Some(vec![6.0, 2.0, 6.0, 6.0]));
        assert_eq!(
            pattern("--dash-overlay-3"),
            Some(vec![6.0, 2.0, 2.0, 2.0, 2.0, 2.0])
        );
        assert_eq!(pattern("--dash-overlay-9"), None);
        assert_eq!(numbers(":root {\n  --a: 1 x;\n}", "--a"), None);
    }

    fn role_in(css: &str, name: &str) -> Option<Pair> {
        roles(css).get(name).cloned()
    }
}
