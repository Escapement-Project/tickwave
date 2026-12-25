//! What a window makes of what a source tells it.

use Does::{Change, Found, Lost};
use escapement_tickwave_decode::{LINES_AT_MOST, Tick, Window};

/// What a port does at a tick.
#[derive(Clone, Copy, Debug)]
enum Does {
    Change(bool),
    Found(bool),
    Lost,
}

fn tell(w: &mut Window, at: Tick, port: u8, does: Does) {
    match does {
        Change(level) => w.change(at, port, level),
        Found(level) => w.found(at, port, level),
        Lost => w.lost(at, port),
    }
}

const PORTS: [u8; 4] = [0, 1, 5, LINES_AT_MOST as u8 - 1];

/// An edge: its tick, which of `PORTS` changed, and which are high after it.
type Made = (Tick, [bool; 4], [bool; 4]);

fn edges(w: &Window) -> Vec<Made> {
    let made = w.edges().iter();
    made.map(|e| (e.at, PORTS.map(|p| e.changed(p)), PORTS.map(|p| e.after(p))))
        .collect()
}

/// The edges at `at` of ports that were at `now`. What is found or lost there comes first of all.
/// Then an edge takes the changes port by port, the lowest first, until a port would change twice.
fn wanted(at: Tick, now: &mut [Option<bool>; 4], does: &[Vec<Does>; 4]) -> Vec<Made> {
    for (now, does) in now.iter_mut().zip(does) {
        for d in does {
            match *d {
                Found(level) => *now = Some(level),
                Lost => *now = None,
                Change(_) => {}
            }
        }
    }
    let mut made: Vec<Made> = vec![];
    for (p, does) in does.iter().enumerate() {
        for d in does {
            let &Change(level) = d else { continue };
            if now[p].is_none_or(|now| now == level) {
                continue;
            }
            now[p] = Some(level);
            if made.last().is_none_or(|e| e.1[p]) {
                made.push((at, [false; 4], [false; 4]));
            }
            if let Some(e) = made.last_mut() {
                e.1[p] = true;
                e.2 = now.map(|l| l == Some(true));
            }
        }
    }
    made
}

/// A tick's changes, finds and losses make the same window whichever port's come first, and the
/// edges are those of the rule.
#[test]
fn the_ports_of_a_tick_may_come_in_any_order() {
    let mut r = fastrand::Rng::with_seed(6);
    let (mut remade, mut twice) = (0, 0);
    for case in 0..3_000 {
        let mut now = [(); 4].map(|()| [None, Some(false), Some(true)][r.usize(..3)]);
        let mut starts = [None; LINES_AT_MOST];
        for (&p, now) in PORTS.iter().zip(&now) {
            starts[usize::from(p)] = *now;
        }
        let mut in_order = Window::default();
        in_order.begin(100, starts.iter().copied());
        let mut mixed = in_order.clone();
        let mut want = vec![];
        for at in 0..r.i64(1..8) {
            let mut does = [(); 4].map(|()| {
                let mut does = match r.u8(..10) {
                    0 => vec![Found(r.bool())],
                    1 => vec![Lost],
                    2 => vec![Lost, Found(r.bool())],
                    _ => vec![],
                };
                // Some change nothing: the port isn't known, or is there already.
                does.extend((0..r.usize(..4)).map(|_| Change(r.bool())));
                does
            });
            for (&port, does) in PORTS.iter().zip(&does) {
                for &d in does {
                    tell(&mut in_order, at, port, d);
                }
            }
            let made = wanted(at, &mut now, &does);
            twice += usize::from(made.len() > 1);
            want.extend(made);
            let mut last = 0;
            while does.iter().any(|d| !d.is_empty()) {
                let p = r.usize(..4);
                if !does[p].is_empty() {
                    remade += usize::from(p < last);
                    tell(&mut mixed, at, PORTS[p], does[p].remove(0));
                    last = p;
                }
            }
        }
        assert_eq!(mixed, in_order, "case {case}");
        assert_eq!(edges(&in_order), want, "case {case}");
    }
    assert!(remade > 1_000 && twice > 1_000, "{remade}, {twice}");
}

#[test]
fn a_port_that_does_not_change_makes_no_edge() {
    let last = LINES_AT_MOST as u8 - 1;
    let starts = (0..=u8::MAX).map(|port| (port != 1).then_some(false));
    let mut w = Window::default();
    w.begin(100, starts);
    for port in [1, last + 1, u8::MAX] {
        w.change(3, port, true);
    }
    w.change(3, 0, false);
    assert_eq!(edges(&w), []);
    w.found(4, u8::MAX, true);
    w.found(4, 1, false);
    w.change(5, u8::MAX, true);
    w.change(5, 1, true);
    w.change(6, last, true);
    let on = |k: usize| [0, 1, 2, 3].map(|p| p == k);
    let both = [false, true, false, true];
    assert_eq!(edges(&w), [(5, on(1), on(1)), (6, on(3), both)]);
}
