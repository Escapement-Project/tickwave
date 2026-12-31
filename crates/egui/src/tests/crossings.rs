//! The digital channel that two levels give of an analog one, as a viewer's threads read it for the form
//! that makes one, beside a wire that was recorded with it.

use std::task::Poll;

use escapement_tickwave_look::thresholds::Thresholds;
use escapement_tickwave_look::{Crossings, Tails, rests};
use escapement_tickwave_view::columns::{Edges, Grid, digital_from_edges};
use escapement_tickwave_view::{Error, Recording};

use super::*;

/// The levels that DIO3 follows I at: over 1 mA, in steps of 1 nA.
const AT: Thresholds = Thresholds {
    low: 0.001,
    high: 0.001_000_001,
};

fn viewer_of(file: Vec<u8>) -> Viewer {
    let file: Arc<dyn Bytes> = Arc::new(file);
    let open = move || Ok(Arc::clone(&file));
    let ctx = egui::Context::default();
    Viewer::open_bytes(&ctx, open, ViewerOptions::default(), None).unwrap()
}

fn answer<T: Send + 'static>(
    v: &Viewer,
    read: impl Fn(&Recording, &AtomicBool) -> Result<T, Error> + Send + 'static,
) -> Result<T, String> {
    let asked = v.answered(read);
    for _ in 0..2000 {
        match asked.answer() {
            Poll::Ready(is) => return is.expect("an answer"),
            Poll::Pending => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    panic!("no answer");
}

#[test]
fn a_moved_channel_between_levels_is_the_wire_that_follows_it() {
    // For 37 pairs of 100, and 2 of every 1,000 more.
    let mut capture = Capture::new(100_000, 200_000, |i| match (i % 100, i % 1000) {
        (20..57, _) | (_, 700..702) => 3_000_000 + i % 7,
        _ => 1_000 + i % 5,
    });
    capture.dio = true;
    let v = viewer_of(capture.write());
    v.shape(vec![(I, 400), (DIO3, 400)]);
    until("they are moved", || !v.read_as().2.is_empty());
    let tails = Arc::new(Tails::default());
    let (x0, per, count) = (1_000.0, 7.25, 700);
    let kept = Arc::clone(&tails);
    let (drawn, wire) = answer(&v, move |rec, cancel| {
        let grid = Grid { x0, per, count };
        let drawn = Crossings::new(rec, I, AT, &kept, cancel)?.trace(&grid)?;
        let (from, to) = (x0 as i64, (x0 + per * count as f64) as i64);
        let (level, ticks) = rec.edges(DIO3, from, to, cancel)?;
        let wire = digital_from_edges(
            &grid,
            &Edges {
                level,
                ticks: &ticks,
            },
            from as f64,
            to as f64,
        );
        Ok((drawn.columns, wire))
    })
    .unwrap();
    assert_eq!(drawn, wire);
    let (edges, wire, near) = answer(&v, move |rec, cancel| {
        let crossings = Crossings::new(rec, I, AT, &tails, cancel)?;
        let (_, wire) = rec.edges(DIO3, 0, i64::MAX, cancel)?;
        Ok((
            crossings.count(0..u64::MAX)?,
            wire.len() as u64,
            crossings.nearest(4_973, 5)?,
        ))
    })
    .unwrap();
    assert_eq!(edges, wire);
    // Pair 457's, moved.
    assert_eq!(near.map(|e| (e.tick, e.high)), Some((4_570 + 400, false)));
}

#[test]
fn levels_to_start_on_are_read_or_why_there_are_none() {
    let v = viewer_of(OVERLAID.to_vec());
    let of = |channel| answer(&v, move |rec, cancel| rests(rec, channel, cancel));
    let [low, high] = of(0).unwrap().expect("two values");
    assert!(low < high, "{low} {high}");
    assert_eq!(of(99).unwrap_err(), Error::NoChannel(99).to_string());
}
