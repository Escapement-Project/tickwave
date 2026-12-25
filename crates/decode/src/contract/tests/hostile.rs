//! Input that no honest side gives: a run that lies, as one of a decoder loaded at run time may, and
//! a checkpoint's bytes that were changed.

use super::kit::*;
use crate::{
    contract::{
        run::{Answer, Batch, Feed, Input, Run, Step, Stopped, WireRun},
        *,
    },
    output::{CutBy, Tick},
};

/// Takes all it is shown, and says so but for one thing.
struct Lies(u8);

const LIES: u8 = 13;

impl Run for Lies {
    fn begin(&mut self, _: Tick, _: &mut Batch) -> Result<(), Broke> {
        Ok(())
    }

    fn save(&self, _: &mut Vec<u8>) -> Result<(), String> {
        Ok(())
    }

    fn load(&mut self, _: &[u8]) -> Result<(), String> {
        Ok(())
    }
}

impl WireRun for Lies {
    fn read(&mut self, input: &Input<'_>, _: &mut Batch) -> Answer {
        let n = input.edges.len();
        let known = input.known;
        let mut a = Answer {
            taken: n,
            at: known,
            framed: true,
            lets_go: None,
            floor: known,
            stop: match input.cut {
                Some(_) => Stopped::Cut {
                    from: known,
                    clear: known,
                },
                None => Stopped::More,
            },
        };
        match self.0 {
            0 => a.taken = n + 1,
            1 => a.floor = Tick::MAX,
            2 => a.floor = Tick::MIN,
            3 => a.at = Tick::MAX,
            4 => a.at = Tick::MIN,
            5 => a.lets_go = Some(usize::MAX),
            // Takes nothing, and goes on for ever.
            6 => (a.taken, a.at, a.stop) = (0, input.at, Stopped::Full),
            7 if input.cut.is_none() => {
                a.stop = Stopped::Cut {
                    from: known,
                    clear: known,
                }
            }
            // Its frame began after the first edge it couldn't take.
            11 if input.cut.is_some() => {
                a.stop = Stopped::Cut {
                    from: known,
                    clear: known - 1,
                }
            }
            12 => a.stop = Stopped::More,
            8 if input.cut.is_some() => {
                a.stop = Stopped::Cut {
                    from: known,
                    clear: Tick::MAX,
                }
            }
            9 if input.cut.is_some() => {
                a.stop = Stopped::Cut {
                    from: Tick::MIN,
                    clear: known,
                }
            }
            _ => {}
        }
        a
    }

    fn cut(&mut self, _: Cut, _: Tick, _: &mut Batch) -> Result<Option<Tick>, Broke> {
        Ok((self.0 == 10).then_some(Tick::MIN))
    }
}

#[test]
fn a_run_that_lies_is_stopped() {
    let changes = (0..1000).map(|k| (10 + 5 * k, 0, k % 2 == 0)).collect();
    let lines = wire(1, 0, 6000, changes);
    for how in ways().into_iter().filter(|w| !w.restored) {
        for lie in 0..LIES {
            let ran = run(&|| Box::new(Lies(lie)), &lines, how);
            assert_eq!(ran.why(), Some(Breach::Lied), "lie {lie}, {how:?}");
        }
        assert_eq!(run(&|| Box::new(Lies(LIES)), &lines, how).why(), None);
    }
}

/// A state with something of each kind that a decoder keeps.
struct Keeps;

#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    n: u64,
    last: Option<Tick>,
    bits: Raw,
    some: Vec<Tick>,
}

impl WireDecoder for Keeps {
    type State = Kept;
    type Frame<'a> = (Tick, Tick);

    plain!();

    fn start(&self, _: Option<Tick>) -> Kept {
        Kept {
            n: 0,
            last: None,
            bits: Raw(0),
            some: vec![],
        }
    }

    fn read(&self, _: &Kept, wire: &mut Wire<'_>) -> Result<(Tick, Tick), Stop> {
        let since = wire.since(0);
        let at = wire.rise(1)?.at;
        wire.level_at(0, at + 3)?;
        Ok((at, at - since.max(wire.before(1))))
    }

    fn take(&self, s: &mut Kept, (at, dt): (Tick, Tick), out: &mut Out<'_>) {
        let long = s.last.is_some_and(|last| at - last > dt);
        (s.n, s.last) = (s.n + 1, Some(at));
        s.bits.0 = s.bits.0 << 1 | u64::from(long);
        if s.some.len() > 4 {
            s.some.clear();
        }
        s.some.push(at);
        out.item(WHOLE_KIND, at).close(at + 3);
    }

    fn cut(&self, s: &mut Kept, _: Cut, _: &mut Out<'_>) {
        s.last = None;
    }
}

/// Reads on from `bytes`, whatever they make. Whether they made anything.
fn reads_on(bytes: &[u8], lines: &Lines) -> bool {
    let mut feed = Feed::new(frames::<Keeps>(), 2);
    let Ok(at) = feed.load(bytes) else {
        return false;
    };
    let stretch = &lines.stretches[0];
    if at.is_none() {
        feed.begin(stretch.start, stretch.levels);
    }
    for &(t, line, level) in stretch
        .changes
        .iter()
        .filter(|c| at.is_none_or(|at| c.0 >= at))
    {
        feed.changes([(t, line, level)]);
    }
    feed.known(stretch.end);
    feed.end(CutBy::Gap);
    let mut batch = Batch::default();
    for _ in 0..10_000 {
        if let Err(_) | Ok(Step::Wants) = feed.step(&mut batch) {
            return true;
        }
    }
    panic!("it never ends");
}

#[test]
fn a_changed_checkpoint_is_an_error_or_a_state_and_never_a_panic() {
    let mut r = fastrand::Rng::with_seed(1);
    let changes = (0..400).map(|k| (10 + 4 * k, (k % 3 == 0).into(), k % 2 == 0));
    let lines = wire(2, 0, 2000, changes.collect());
    let mut feed = Feed::new(frames::<Keeps>(), 2);
    feed.begin(0, 0);
    for &(t, line, level) in &lines.stretches[0].changes[..200] {
        feed.changes([(t, line, level)]);
    }
    feed.known(809);
    while feed.step(&mut Batch::default()) != Ok(Step::Wants) {}
    let mut saved = vec![];
    feed.save(&mut saved).unwrap();
    assert!(reads_on(&saved, &lines));
    let of_three_lines = Feed::new(frames::<Keeps>(), 3).load(&saved);
    assert!(of_three_lines.is_err_and(|why| why.contains("lines")));

    let mut made = 0;
    for _ in 0..20_000 {
        let mut bytes = saved.clone();
        for _ in 0..r.usize(1..4) {
            match r.u8(..4) {
                0 => bytes.truncate(r.usize(..=bytes.len())),
                1 => bytes.insert(r.usize(..=bytes.len()), r.u8(..)),
                _ if bytes.is_empty() => {}
                _ => {
                    let k = r.usize(..bytes.len());
                    bytes[k] = r.u8(..);
                }
            }
        }
        made += usize::from(reads_on(&bytes, &lines));
    }
    assert!((1000..19_000).contains(&made), "{made}");
}
