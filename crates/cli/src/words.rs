//! What several commands say of a recording, in the same words.

use escapement_tickwave_format::header::Header;
use escapement_tickwave_import::drift;
use tracing::{info, warn};

use crate::TARGET;

/// Every channel's blocks.
pub fn blocks(h: &Header) -> u64 {
    h.channels.iter().map(|c| c.blocks).sum()
}

/// `n` annotations, as a line says them: "1 annotation", "2 annotations".
pub fn annotations(n: u64) -> String {
    match n {
        1 => "1 annotation".into(),
        n => format!("{n} annotations"),
    }
}

/// A tick as seconds, to the decimal place of one tick and no further: as many digits as the
/// timebase carries. Ticks where the arithmetic would pass u128.
pub fn seconds(ticks: i64, header: &Header) -> String {
    let (num, den) = (
        u128::from(header.timebase.num()),
        u128::from(header.timebase.den()),
    );
    let ticks = ticks.max(0) as u128;
    let mut places = 0;
    while 10u128.pow(places) * den < num {
        places += 1;
    }
    let unit = 10u128.pow(places);
    let Some(scaled) = ticks
        .checked_mul(den)
        .and_then(|t| t.checked_mul(unit))
        .and_then(|t| t.checked_mul(2))
        .map(|t| (t + num) / (2 * num))
    else {
        return format!("{ticks} ticks");
    };
    match places {
        0 => format!("{scaled} s"),
        p => format!(
            "{}.{:0width$} s",
            scaled / unit,
            scaled % unit,
            width = p as usize
        ),
    }
}

/// A drift as `info` and `verify` state it.
pub fn describe_drift(h: &Header, d: &drift::Drift) -> String {
    let name = |p: &drift::Periodic| &h.channels[p.channel].name;
    format!(
        "drift: {} (source {}) against {} (source {}): {:+.1} ± {:.1} ppm, the stretch source {} \
         would take to tick as source {} does; periods {:.6} ms and {:.6} ms over {} and {} rises, \
         {:.1} µs and {:.1} µs rms off a straight line",
        name(&d.a),
        d.a.source,
        name(&d.b),
        d.b.source,
        d.ppm,
        d.ppm_se,
        d.a.source,
        d.b.source,
        d.a.period * 1e3,
        d.b.period * 1e3,
        d.a.rises,
        d.b.rises,
        d.a.rms * 1e6,
        d.b.rms * 1e6,
    )
}

/// `names` as a line lists them: the first few, and how many more.
pub fn listed(names: &[String]) -> String {
    const SHOWN: usize = 8;
    let shown = names[..names.len().min(SHOWN)].join(", ");
    match names.len().saturating_sub(SHOWN) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// What repair or a re-cut says of what it wrote again: each annotation line it left out, as it
/// would not resolve, what it carried that this version doesn't know, by generator, the samples it
/// left out of a derived channel's operand, as the other holds none beside them, and what the
/// hand-written file of a cut-off recording's bundle held, which the copy doesn't.
pub struct Rewritten {
    pub left_out: Vec<String>,
    pub carried: Vec<String>,
    pub trimmed: Vec<String>,
    pub hand_written: Vec<String>,
}

impl Rewritten {
    pub fn report(&self) {
        for why in &self.left_out {
            warn!(target: TARGET, "left out an annotation that would not resolve: {why}");
        }
        for what in &self.carried {
            info!(target: TARGET, "{what}");
        }
        for what in &self.trimmed {
            warn!(target: TARGET, "{what}");
        }
        if !self.hand_written.is_empty() {
            warn!(
                target: TARGET,
                "left out what the bundled hand-written file holds: {}",
                listed(&self.hand_written)
            );
        }
    }
}
