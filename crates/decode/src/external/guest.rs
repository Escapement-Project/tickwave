//! A module's side of the boundary: the calls of [`Op`](super::Op) answered by a run of a decoder
//! written against the contract. `export_decoders!` gives a module its three exports.

use super::{BROKE, CUT, FULL, Head, MORE, breach_number};
use crate::{
    Tick,
    contract::{
        Broke, Cut, flat,
        run::{Batch, ItemRun, Reads, Run, Stopped, WireRun},
    },
    host::{Bound, Factory, Made},
};
use std::cell::{Cell, RefCell};

enum Runs {
    Wire(Box<dyn WireRun>),
    Items(Box<dyn ItemRun>),
}

impl Runs {
    fn as_run(&mut self) -> &mut dyn Run {
        match self {
            Self::Wire(r) => &mut **r,
            Self::Items(r) => &mut **r,
        }
    }

    fn holds(&self) -> Tick {
        match self {
            Self::Wire(_) => Tick::MAX,
            Self::Items(r) => r.holds().unwrap_or(Tick::MAX),
        }
    }
}

/// An instance's run, and the room it reads and answers in.
#[derive(Default)]
struct Guest {
    run: Option<Runs>,
    input: flat::Taken,
    of: Batch,
    reads: Vec<Reads>,
    out: Batch,
    answer: Vec<u8>,
}

thread_local! {
    static GUEST: RefCell<Guest> = RefCell::default();
    /// What the host writes a call's input in.
    static ROOM: RefCell<Vec<u8>> = const { RefCell::new(vec![]) };
    /// What a panic said. A call that ended in one never gave `GUEST` back.
    static SAID: RefCell<Vec<u8>> = const { RefCell::new(vec![]) };
    static HEARS: Cell<bool> = const { Cell::new(false) };
}

pub fn room(len: u32) -> u32 {
    ROOM.with_borrow_mut(|room| {
        room.resize(len as usize, 0);
        room.as_ptr() as usize as u32
    })
}

/// Answers call `op` of the first `len` bytes of the room, for the decoders `factories` gives.
pub fn call(op: u32, len: u32, factories: fn() -> Vec<Factory>) -> u64 {
    if op == super::Op::Said as u32 {
        return SAID.with_borrow(|said| at(said));
    }
    if !HEARS.replace(true) {
        std::panic::set_hook(Box::new(|info| {
            SAID.with_borrow_mut(|said| {
                said.clear();
                said.extend_from_slice(&0u32.to_le_bytes());
                said.extend_from_slice(info.to_string().as_bytes());
            });
        }));
    }
    GUEST.with_borrow_mut(|g| {
        ROOM.with_borrow(|room| {
            let input = room.get(..len as usize).expect("the input is in the room");
            g.answer.clear();
            g.answer(op, input, factories);
        });
        at(&g.answer)
    })
}

fn at(bytes: &[u8]) -> u64 {
    (bytes.len() as u64) << 32 | u64::from(bytes.as_ptr() as usize as u32)
}

/// A host that writes what this module can't read isn't one, which ends the call.
const NO_HOST: &str = "the input is as the host writes it";

impl Guest {
    fn answer(&mut self, op: u32, input: &[u8], factories: fn() -> Vec<Factory>) {
        match op {
            0 => {
                let all = factories();
                let all: Vec<_> = all.iter().map(|f| &**f.definition()).collect();
                self.says(serde_json::to_vec(&all).map_err(|e| e.to_string()));
            }
            1 => {
                let done = self.bind(input, factories);
                self.says(done.map(|()| vec![]));
            }
            2 => {
                let at = flat::From(input).i64().expect(NO_HOST);
                self.gives(|run, out| run.as_run().begin(at, out).map(|()| Head::default()));
            }
            3 => self.read(input),
            4 => {
                let mut from = flat::From(input);
                let mut n = || from.i64().expect(NO_HOST);
                let (at, by, begins) = (n(), n(), n());
                let by = u32::try_from(by).ok().and_then(flat::get_cut).flatten();
                let cut = Cut {
                    at,
                    by: by.expect(NO_HOST),
                };
                self.gives(|run, out| {
                    let clear = match run {
                        Runs::Wire(run) => run.cut(cut, begins, out)?,
                        Runs::Items(run) => run.cut(cut, begins, out).map(|()| None)?,
                    };
                    Ok(Head {
                        clear,
                        ..Head::default()
                    })
                });
            }
            5 => self.items(input),
            6 => {
                let mut state = vec![];
                let run = self.run.as_mut().expect("it is bound");
                let saved = run.as_run().save(&mut state);
                self.says(saved.map(|()| state));
            }
            7 => {
                let run = self.run.as_mut().expect("it is bound");
                let loaded = run.as_run().load(input);
                let holds = run.holds();
                self.says(loaded.map(|()| holds.to_le_bytes().to_vec()));
            }
            _ => self.says(Err(format!("it knows no call {op}"))),
        }
    }

    fn says(&mut self, what: Result<Vec<u8>, String>) {
        let (tag, bytes) = match what {
            Ok(bytes) => (0u32, bytes),
            Err(why) => (1, why.into_bytes()),
        };
        self.answer.extend_from_slice(&tag.to_le_bytes());
        self.answer.extend_from_slice(&bytes);
    }

    fn bind(&mut self, input: &[u8], factories: fn() -> Vec<Factory>) -> Result<(), String> {
        let (decoder, bound, from) = Bound::get(input).ok_or("its binding doesn't read")?;
        let all = factories();
        let factory = all.get(decoder).ok_or("it holds no such decoder")?;
        self.run = Some(match factory.make(&bound, from) {
            Made::Wire(run) => Runs::Wire(run),
            Made::Items(run) => Runs::Items(run),
            Made::Refused(why) => return Err(why.to_string()),
            _ => return Err("a decoder is made of its trait".into()),
        });
        Ok(())
    }

    /// Answers with what `f` has the run give.
    fn gives(&mut self, f: impl FnOnce(&mut Runs, &mut Batch) -> Result<Head, Broke>) {
        let run = self.run.as_mut().expect("it is bound");
        self.out.clear();
        let mut head = f(run, &mut self.out).unwrap_or_else(|broke| Head {
            at: broke.at,
            ..broken(broke)
        });
        head.floor = run.holds();
        self.answers(&head);
    }

    fn answers(&mut self, head: &Head) {
        head.put(&mut self.answer);
        flat::put_batch(&self.out, &mut self.answer);
    }

    fn read(&mut self, input: &[u8]) {
        self.input.read(input).expect(NO_HOST);
        let Some(Runs::Wire(run)) = &mut self.run else {
            panic!("only a decoder of the wire reads it");
        };
        self.out.clear();
        flat::set_room(&mut self.out, self.input.room);
        let a = run.read(&self.input.input(), &mut self.out);
        let stop = match a.stop {
            Stopped::More => Head {
                stop: MORE,
                ..Head::default()
            },
            Stopped::Full => Head {
                stop: FULL,
                ..Head::default()
            },
            Stopped::Cut { from, clear } => Head {
                stop: CUT,
                from,
                clear: Some(clear),
                ..Head::default()
            },
            Stopped::Broke(broke) => broken(broke),
        };
        self.answers(&Head {
            framed: a.framed,
            taken: a.taken as u64,
            at: a.at,
            lets_go: a.lets_go.map(|n| n as u64),
            floor: a.floor,
            ..stop
        });
    }

    fn items(&mut self, input: &[u8]) {
        let mut from = flat::From(input);
        let room = from.u32().expect(NO_HOST);
        if from.u32().expect(NO_HOST) != 0 {
            self.reads = flat::get_reads(&mut from).expect(NO_HOST);
        }
        flat::get_batch(&mut from, &mut self.of).expect(NO_HOST);
        flat::set_room(&mut self.out, room as usize);
        let (of, reads) = (
            std::mem::take(&mut self.of),
            std::mem::take(&mut self.reads),
        );
        self.gives(|run, out| {
            let Runs::Items(run) = run else {
                panic!("only a stacked decoder reads items");
            };
            Ok(Head {
                taken: run.items(&reads, &of, 0, out)? as u64,
                ..Head::default()
            })
        });
        (self.of, self.reads) = (of, reads);
    }
}

fn broken(Broke { at, why }: Broke) -> Head {
    Head {
        stop: BROKE,
        from: at,
        breach: breach_number(why),
        ..Head::default()
    }
}

/// Makes the crate a module that tickwave loads, holding the decoders that each [`Factory`] given
/// makes: `export_decoders!(Factory::frames::<OneWire>())`. The crate is a `cdylib`, built for
/// `wasm32-unknown-unknown`.
#[macro_export]
macro_rules! export_decoders {
    ($($factory:expr),+ $(,)?) => {
        const _: () = {
            fn factories() -> Vec<$crate::Factory> {
                vec![$($factory),+]
            }

            #[unsafe(no_mangle)]
            extern "C" fn tickwave_abi_2() {}

            #[unsafe(no_mangle)]
            extern "C" fn tickwave_room(len: u32) -> u32 {
                $crate::external::guest::room(len)
            }

            #[unsafe(no_mangle)]
            extern "C" fn tickwave_call(op: u32, len: u32) -> u64 {
                $crate::external::guest::call(op, len, factories)
            }
        };
    };
}
