//! The names a recording's channels show under. A dump from a simulator names each wire by its whole
//! path, and the scopes that all of its wires are in say nothing of any of them: a view leaves those
//! out (`shown`). What is copied, saved, cited or typed has the name whole. Both keep to the cases in
//! testdata/view/names.json.

use escapement_tickwave_view::Recording;

/// Whether a wire's own name, or a scope's, can begin with `c`.
fn begins(c: char) -> bool {
    c.is_alphabetic() || matches!(c, '_' | '\\' | '$')
}

/// Whether `name` is a wire's path through a simulator's scopes, as `top.i2c.scl`: many of a recording
/// then begin alike, and its end says which it is. web/src/render/fit.ts's `isPath`.
pub fn is_path(name: &str) -> bool {
    let last = name.rsplit(['.', '/']).next().map_or(0, str::len);
    name.starts_with(begins)
        && (1..name.len()).contains(&last)
        && !name.contains(char::is_whitespace)
}

/// The name each of `channels` shows under, each by its own and whether it is worked out from others:
/// without the scopes that all the others share, and whole where they share none or one isn't a path.
///
/// It turns on the recording's channels alone, not on which of them a view shows or in what order. No
/// two come out alike, and none begins as no name would, as the `1` of `D0.1`: more of the path stays
/// then.
pub fn shown<'n>(channels: &[(&'n str, bool)]) -> Vec<&'n str> {
    let (worked_out, wires): (Vec<_>, Vec<_>) = channels.iter().partition(|(_, worked)| *worked);
    // A lone wire shares its scopes with none, and a slash in it may part two names it has: SWDIO/TMS.
    let ends: &[char] = if wires.len() == 1 {
        &['.']
    } else {
        &['.', '/']
    };
    let reads = |scopes: &str| {
        wires.iter().all(|(name, _)| {
            (name.strip_prefix(scopes)).is_some_and(|rest| {
                rest.starts_with(begins) && !worked_out.iter().any(|(other, _)| *other == rest)
            })
        })
    };
    let first = wires.first().map_or("", |(name, _)| *name);
    let scopes = match wires.iter().all(|(name, _)| is_path(name)) {
        true => (first.rmatch_indices(ends).map(|(at, _)| &first[..=at])).find(|s| reads(s)),
        false => None,
    };
    let from = scopes.map_or(0, str::len);
    let short = |&(name, worked): &(&'n str, bool)| if worked { name } else { &name[from..] };
    channels.iter().map(short).collect()
}

/// `shown`, of the channels of `recording`.
pub fn of(recording: &Recording) -> Vec<String> {
    let channels = recording.channels().iter().enumerate();
    // A channel worked out from others has no shaping of its own, or one that says at which levels.
    let worked = |c| (recording.shaping(c)).is_none_or(|shaping| shaping.levels.is_some());
    let channels: Vec<(&str, bool)> = channels
        .map(|(c, info)| (info.name.as_str(), worked(c)))
        .collect();
    shown(&channels).into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> serde_json::Value {
        serde_json::from_str(include_str!("../../../testdata/view/names.json")).unwrap()
    }

    fn strings(list: &serde_json::Value) -> Vec<&str> {
        let list = list.as_array().unwrap().iter();
        list.map(|n| n.as_str().unwrap()).collect()
    }

    #[test]
    fn a_path_is_told_by_its_letters() {
        let table = table();
        for (names, want) in [("paths", true), ("names", false)] {
            for name in strings(&table[names]) {
                assert_eq!(is_path(name), want, "{name:?}");
            }
        }
    }

    #[test]
    fn a_name_goes_without_the_scopes_that_all_share() {
        for row in table()["shown"].as_array().unwrap() {
            let worked_out = row.get("worked_out").map_or(vec![], strings);
            let of = |name| (name, worked_out.contains(&name));
            let channels: Vec<_> = strings(&row["channels"]).into_iter().map(of).collect();
            assert_eq!(shown(&channels), strings(&row["as"]), "{row}");
        }
    }
}
