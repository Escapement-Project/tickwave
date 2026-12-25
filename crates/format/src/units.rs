//! SI prefixes on a channel's unit: a readout puts one on, and a figure somebody types has one to
//! take off.

/// The prefixes in use, largest first, each with the power of ten it stands for.
pub const PREFIXES: [(i32, &str); 8] = [
    (9, "G"),
    (6, "M"),
    (3, "k"),
    (0, ""),
    (-3, "m"),
    (-6, "µ"),
    (-9, "n"),
    (-12, "p"),
];

/// The units a prefix is read off. Any other is as it's written: the `p` of `psi` and the `m` of
/// `mol` aren't prefixes.
const PREFIXED: [&str; 21] = [
    "A", "V", "W", "Ω", "Hz", "s", "m", "g", "N", "Pa", "J", "C", "F", "H", "T", "G", "K", "°C",
    "Wh", "Ah", "bar",
];

/// Units that only look like a prefixed one: acidity, and gauss as datasheets also write it.
const WHOLE: [&str; 2] = ["pH", "Gs"];

/// The power of ten `unit`'s prefix stands for, and the unit without it: `mA` is `(-3, "A")`, and
/// `mm/s` is `(-3, "m/s")`. A unit without a prefix is itself, at 0. Micro is also read as `u`.
pub fn split(unit: &str) -> (i32, &str) {
    let head = unit.split(['/', '·']).next().unwrap_or(unit);
    if WHOLE.contains(&head) || PREFIXED.contains(&head) {
        return (0, unit);
    }
    let micro = [(-6, "u"), (-6, "\u{3bc}")];
    (PREFIXES.into_iter().chain(micro))
        .filter(|(exp, _)| *exp != 0)
        .find(|(_, prefix)| {
            head.strip_prefix(prefix)
                .is_some_and(|base| PREFIXED.contains(&base))
        })
        .map_or((0, unit), |(exp, prefix)| (exp, &unit[prefix.len()..]))
}
