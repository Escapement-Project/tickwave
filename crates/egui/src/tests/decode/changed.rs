//! What a view draws while a change of its decoders is bound and decoded: what it drew before.

use super::shelf::drawn;
use super::{
    Configuring, Duration, Harness, Instant, Recipe, Running, configuring_with, fixture, opening,
    registry, stepped,
};
use crate::decode::{Asked, Before, Change, Decode, DecodeOptions};
use crate::tests::finished;
use escapement_tickwave_decode::{Id, Setting};
use std::collections::BTreeSet;

/// SWD twice, and ADIv5 on the second.
pub(super) const THREE: &str = r#"
[[decode]]
id = "again"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "swd"
decoder = "swd"
version = 1
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

/// The first transfer selected, which the rows and the card say, over a few of them.
fn at_a_transfer(keeps_drawn: Duration) -> Harness<'static, Configuring> {
    let first = Id::new(escapement_tickwave_decoders::swd::TRANSFER, 377_095_057);
    let options = DecodeOptions {
        keeps_drawn: Some(keeps_drawn),
        ..DecodeOptions::default()
    };
    let mut h = configuring_with(THREE, 377_000_000..377_600_000, options);
    // The rows below one that goes slide into its place, cut off by the graph's end meanwhile.
    h.state_mut().motion = false;
    stepped(&mut h, "decoded", settled);
    h.state_mut().decoded.chosen.selected = Some((1, first));
    h.run_steps(5);
    h
}

fn settled(d: &Decode) -> bool {
    finished(d) && !d.busy()
}

/// The words drawn, but for the counts at the foot, which grow with the pass.
fn words(h: &Harness<'_, Configuring>) -> BTreeSet<String> {
    let count = |w: &String| w.chars().all(|c| c.is_ascii_digit());
    drawn(h).into_iter().filter(|w| !count(w)).collect()
}

/// The words `h` draws in every frame of `change`, of those it draws both before it and after.
fn across(h: &mut Harness<'static, Configuring>, change: Change) -> (usize, BTreeSet<String>) {
    let before = words(h);
    h.state_mut().decoded.decoders.change = Some(change);
    let mut frames = vec![];
    let t = Instant::now();
    let mut rest = 0;
    while rest < 5 {
        h.step();
        frames.push(words(h));
        rest = if settled(&h.state().decode) {
            rest + 1
        } else {
            0
        };
        assert!(t.elapsed() < Duration::from_secs(10), "decoded again");
    }
    let after = words(h);
    let both: BTreeSet<String> = before.intersection(&after).cloned().collect();
    for (n, frame) in frames.iter().enumerate() {
        let lost: Vec<&String> = both.difference(frame).collect();
        assert!(lost.is_empty(), "frame {n} of {}: {lost:?}", frames.len());
    }
    (frames.len(), both)
}

/// The boxes' words, and the card's of the one selected, stand in every frame of a change, whether
/// it binds the decoders afresh or decodes some of them again where they are.
#[test]
fn a_change_of_the_decoders_leaves_no_frame_without_what_stays() {
    let two = vec![("turnaround".to_owned(), Setting::Int(2))];
    for change in [
        Change::Remove(0),
        Change::Settings(0, two),
        Change::Remove(2),
    ] {
        let mut h = at_a_transfer(Duration::MAX);
        let (frames, both) = across(&mut h, change);
        assert!(frames > 5);
        for word in ["Read DP 0x00: OK", "WAIT runs"] {
            assert!(both.contains(word), "{word}: {both:?}");
        }
    }
}

/// What was drawn before goes once it has stood as long as the host has it stand, and at once where
/// nothing is left to run.
#[test]
fn what_was_drawn_before_a_change_goes_after_a_while_or_with_nothing_left_to_run() {
    let window = 377_000_000..377_600_000;
    let changed = |keeps_drawn: Duration| {
        let options = DecodeOptions {
            keeps_drawn: Some(keeps_drawn),
            ..DecodeOptions::default()
        };
        let recipe = Recipe::parse(THREE).unwrap();
        let open = opening(fixture());
        let mut r = Running::bind(&open, &registry(), &recipe, &options).unwrap();
        let asked = Asked {
            window: window.clone(),
            width: 900.0,
            per_second: 1e9,
        };
        r.ask(&asked).unwrap();
        while r.host.step().unwrap() | r.after_step() {}
        r.rebind(0, &[]).unwrap();
        assert!(r.keeps(0));
        (r, options)
    };
    for (most, rests, goes) in [
        (Duration::MAX, false, false),
        (Duration::MAX, true, true),
        (Duration::ZERO, false, true),
    ] {
        let (mut r, options) = changed(most);
        assert_eq!(Before::default().let_go(&mut r, rests, &options), goes);
        assert_eq!(r.source(0, &window).items.is_empty(), goes);
    }
}
