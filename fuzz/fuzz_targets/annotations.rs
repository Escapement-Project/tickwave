//! Sidecars: the hand-written file and its included files, resolved against a fixture's header as
//! TOML and as JSON, leniently, their roles, their stored view, their analyses, their overlays and
//! their persistence views, each alias of a decoded item joined with an annotation the sidecar
//! gives as its item, the hand-written file read as a recipe, and the helpers that read one file
//! alone. Overlays are read against unavailable's header too, whose analog and derived channels an
//! overlay may name, some of them in one unit; persistence views against each header, one as TOML
//! and the other as JSON.
#![no_main]

use std::sync::LazyLock;

use escapement_tickwave_format::annotations::{self, Included};
use escapement_tickwave_format::decode::Footer;
use escapement_tickwave_format::header::Header;
use libfuzzer_sys::fuzz_target;

static HEADER: LazyLock<Header> = LazyLock::new(|| {
    Footer::parse_file(include_bytes!("../../web/fixtures/identify-swd.tickwave"))
        .unwrap()
        .header
});

static ANALOG: LazyLock<Header> = LazyLock::new(|| {
    Footer::parse_file(include_bytes!("../../web/fixtures/unavailable.tickwave"))
        .unwrap()
        .header
});

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut parts = text.split('\0');
    let hand = parts.next().unwrap_or_default();
    let rest: Vec<&str> = parts.collect();
    let included: Vec<Included<'_>> = rest
        .chunks(2)
        .map(|p| Included {
            name: p[0],
            text: p.get(1).copied().unwrap_or_default(),
        })
        .collect();
    let lenient = annotations::resolve_lenient(hand, &included, &HEADER, None);
    if let Some(a) = lenient.annotations.first() {
        for (_, alias) in &lenient.pending {
            let _ = alias.resolve(annotations::Item {
                start: a.start,
                end: a.end,
                channels: a.channels.clone(),
                label: a.label.clone(),
                measure: a.measure.clone(),
                values: a.values.clone(),
            });
        }
    }
    // What a reader shows with nothing left out is what the check passes.
    let strict = annotations::resolve(hand, &included, &HEADER, None);
    assert_eq!(strict.is_ok(), lenient.problems.is_empty());
    let _ = annotations::analyses(hand, &included, &HEADER);
    let _ = annotations::analyses_json(hand, &included, &HEADER);
    let _ = annotations::recipe(hand);
    let _ = annotations::roles(hand, &included);
    let _ = annotations::roles_json(hand, &included);
    let _ = annotations::view(hand, &HEADER);
    let _ = annotations::view_json(hand, &HEADER);
    let _ = annotations::overlays(hand, &ANALOG);
    let _ = annotations::overlays_json(hand, &ANALOG);
    let _ = annotations::persistences(hand, &included, &ANALOG);
    let _ = annotations::persistences_json(hand, &included, &HEADER);
    let _ = annotations::resolve(hand, &included, &HEADER, Some("identify-swd.tickwave"));
    let _ = annotations::resolve_json(hand, &included, &HEADER, None);
    let _ = annotations::resolve_lenient_json(hand, &included, &HEADER, None);
    let _ = annotations::hand_written_count(hand);
    for i in &included {
        let _ = annotations::generator_source(i.text);
        let _ = annotations::generator_roles(i.text);
    }
    for line in hand.lines().take(8) {
        let _ = annotations::ticks(&annotations::Time::Text(line.into()), HEADER.timebase);
        let _ = annotations::Citation::parse(line);
        let _ = annotations::persistence::Anchor::parse(line);
    }
});
