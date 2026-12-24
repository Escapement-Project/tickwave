//! What `step_times` and `view_times` share: a stack over a recording, as a view decodes it, and
//! the figures they print.

use escapement_tickwave_decode::contract::run;
use escapement_tickwave_decode::{AnalysisId, Host, InputSpec, Span, Tick, name, wire::WireSource};
use escapement_tickwave_decoders::{adiv5, cjtag, jtag, swd};
use escapement_tickwave_view::Recording;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// The stack `kind` names over `rec`, its wire decoder reading windows of `window` ticks, every
/// analysis keeping every item where `keep` and none where not; and its wire analysis. `swd` is
/// SWD, ADIv5 and MEM-AP; `jtag`, JTAG; `cjtag`, cJTAG with JTAG on it.
pub fn stack(
    rec: &Arc<Recording>,
    kind: &str,
    window: Tick,
    keep: bool,
) -> Result<(Host, AnalysisId), Error> {
    let keep = || {
        if keep {
            vec![Span {
                start: Tick::MIN,
                end: Tick::MAX,
            }]
        } else {
            vec![]
        }
    };
    let channel = |n: &str| rec.channel(n).ok_or_else(|| format!("no {n}"));
    let wire = |channels: Vec<Option<usize>>| -> Result<InputSpec, Error> {
        Ok(InputSpec::Wire {
            source: Box::new(WireSource::with_ports(rec.clone(), channels)?),
            local: None,
        })
    };
    let mut h = Host::default();
    let root = match kind {
        "swd" => {
            let ports = vec![Some(channel("SWCLK")?), Some(channel("SWDIO")?)];
            let s = h.add(
                name("swd"),
                swd::definition(),
                wire(ports)?,
                run::edges::<swd::Swd>().factory,
                &[],
                keep(),
            )?;
            let a = h.add(
                name("adiv5"),
                adiv5::adi_definition(),
                InputSpec::Upstream(s),
                run::items::<adiv5::Adi>().factory,
                &[],
                keep(),
            )?;
            h.add(
                name("mem-ap"),
                adiv5::mem_definition(),
                InputSpec::Upstream(a),
                run::items::<adiv5::Mem>().factory,
                &[],
                keep(),
            )?;
            s
        }
        "jtag" => {
            let mut ports: Vec<_> = ["TCK", "TMS", "TDI"]
                .iter()
                .map(|n| channel(n).map(Some))
                .collect::<Result<_, _>>()?;
            ports.push(rec.channel("TDO"));
            h.add(
                name("jtag"),
                jtag::definition(),
                wire(ports)?,
                jtag::Jtag::factory(window),
                &[],
                keep(),
            )?
        }
        "cjtag" => {
            let ports = vec![Some(channel("TCKC")?), Some(channel("TMSC")?)];
            let c = h.add(
                name("cjtag"),
                cjtag::definition(),
                wire(ports)?,
                cjtag::Cjtag::factory(window),
                &[cjtag::assume_qualified(true)],
                keep(),
            )?;
            h.add(
                name("jtag"),
                jtag::definition(),
                InputSpec::Upstream(c),
                jtag::Jtag::factory(window),
                &[],
                keep(),
            )?;
            c
        }
        _ => return Err(format!("no stack {kind}").into()),
    };
    Ok((h, root))
}

/// `v`'s count, its quantiles `qs` and its most, in milliseconds, `v` sorted in place: p50 for
/// 0.5.
pub fn quantiles(v: &mut [Duration], qs: &[f64]) -> String {
    if v.is_empty() {
        return "none".into();
    }
    v.sort_unstable();
    let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize].as_secs_f64() * 1e3;
    let mut out = format!("n {}", v.len());
    for &q in qs {
        out += &format!("  p{} {:.3}", q * 100.0, at(q));
    }
    out + &format!("  max {:.3} ms", at(1.0))
}

/// Spends `d` on the CPU, as a draw would.
pub fn busy(d: Duration) {
    let t = Instant::now();
    while t.elapsed() < d {
        std::hint::spin_loop();
    }
}
