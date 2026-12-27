//! What a module can do wrong, and that nothing but its own decoder stops.

#[path = "common/build.rs"]
mod modules;
#[path = "../../decoders/tests/common/mod.rs"]
mod wires;

use escapement_tickwave_decode::{
    AnalysisId, Breach, Factory, Host, HostOptions, Setting, Span, StopReason, Tick,
    external::{self, Fault, Hear, Instance, LoadError, Module, Op},
    recipe::Registry,
};
use escapement_tickwave_decoders::{adiv5, swd};
use escapement_tickwave_external::{Compiled, Error, add, load, meter, put};
use modules::module;
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};
use wires::{Line, Wires, Without, wire};

const WHOLE: Span = Span {
    start: Tick::MIN,
    end: Tick::MAX,
};

fn silent() -> Hear {
    Arc::new(|_, _| {})
}

fn wat(text: &str) -> Vec<u8> {
    wat::parse_str(text).unwrap()
}

/// 200 pulses.
fn pulses() -> Wires {
    let edges = (0..400).map(|k| 10 + 5 * k).collect();
    Wires {
        lines: vec![Line {
            edges,
            ..Line::default()
        }],
        end: 3_000,
        reversed: false,
    }
}

#[test]
fn a_decoder_that_fails_stops_alone_and_says_why() {
    let bytes = module("faults", "faults.wasm");
    let cases = [
        ("none", None, ""),
        (
            "panic",
            Some(Breach::Failed),
            "the pulse at 1000 is one too many",
        ),
        ("loop", Some(Breach::TooLong), "it ran for longer"),
        ("recurse", Some(Breach::Failed), "out of bounds"),
        ("allocate", Some(Breach::Failed), "unreachable"),
        ("late", Some(Breach::Late), ""),
        // No failure, so nothing is said but the reason.
        (
            "refuse",
            Some(Breach::Unreadable("fault 6 can't be  [31mread".into())),
            "",
        ),
        (
            "misread",
            Some(Breach::Unreadable(
                "it reads setting 0 as what it isn't".into(),
            )),
            "",
        ),
    ];
    for (fault, why, words) in cases {
        let said = Arc::new(Mutex::new(vec![]));
        let hear = {
            let said = Arc::clone(&said);
            Arc::new(move |_: &str, words: &str| said.lock().unwrap().push(words.to_owned()))
        };
        let mut registry = Registry::default();
        add(&mut registry, &bytes, hear).unwrap();
        let f = &registry.find("test/faulty", 1).unwrap().factory;
        let mut h = Host::new(HostOptions::default());
        let mut added = |name: &'static str, fault: &'static str| -> AnalysisId {
            let settings = [("fault", Setting::Name(fault.into()))];
            let input = wire(pulses(), None);
            h.add(name.into(), f.clone(), input, &settings, vec![WHOLE])
                .unwrap()
        };
        let (bad, good) = (added("bad", fault), added("good", "none"));
        while h.step().unwrap() {}
        let stopped = h.stopped(bad).map(|s| s.why.clone());
        assert_eq!(stopped, why.map(StopReason::Broke), "{fault}");
        assert_eq!(h.stopped(good), None);
        assert_eq!(h.store(good).items().len(), 200);
        let said = said.lock().unwrap();
        assert_eq!(
            said.len(),
            usize::from(!words.is_empty()),
            "{fault}: {said:?}"
        );
        assert!(said.iter().all(|s| s.contains(words)), "{fault}: {said:?}");
    }
}

/// The host knows a field by its number alone, so the module says which one it was.
#[test]
fn a_field_the_decoder_never_declared_is_named() {
    let said = Arc::new(Mutex::new(String::new()));
    let hear = {
        let said = Arc::clone(&said);
        Arc::new(move |_: &str, words: &str| said.lock().unwrap().push_str(words))
    };
    let mut registry = Registry::default();
    add(&mut registry, &module("faults", "faults.wasm"), hear).unwrap();
    let f = registry.find("test/mistyped", 1).unwrap().factory.clone();
    let mut h = Host::new(HostOptions::default());
    let input = wire(pulses(), None);
    let id = h.add("one".into(), f, input, &[], vec![WHOLE]).unwrap();
    while h.step().unwrap() {}
    let why = h.stopped(id).map(|s| s.why.clone());
    assert_eq!(why, Some(StopReason::Broke(Breach::Failed)));
    let said = said.lock().unwrap();
    // The line of the decoder's own source, and not of the kit's.
    assert!(said.starts_with("panicked at src/lib.rs:"), "{said}");
    assert!(
        said.ends_with(r#"no field "adress"; reading has "address""#),
        "{said}"
    );
}

/// A strobe and `lines` of four data lines, for `words` ten ticks apart.
fn bus(words: &[u8], lines: u8) -> Without {
    let each = |at: Tick| 10 * at + 5;
    let strobe = (0..words.len() as Tick).flat_map(|k| [each(k), each(k) + 2]);
    let data = |l: u8| {
        let mut edges = vec![];
        for (k, w) in words.iter().enumerate() {
            if (edges.len() % 2 == 1) != (w >> l & 1 == 1) {
                edges.push(each(k as Tick) - 3);
            }
        }
        edges
    };
    let edges = std::iter::once(strobe.collect()).chain((0..4).map(data));
    let line = |edges| Line {
        edges,
        ..Line::default()
    };
    Without {
        wires: Wires {
            lines: edges.map(line).collect(),
            end: each(words.len() as Tick),
            reversed: false,
        },
        ports: (lines + 1..5).collect(),
    }
}

/// How many lines a binding gives, and what they hold, get to the module, and their levels back.
#[test]
fn a_bus_of_one_line_or_four_reads_as_it_is_bound() {
    let mut registry = Registry::default();
    add(&mut registry, &module("faults", "faults.wasm"), silent()).unwrap();
    let f = &registry.find("test/bus", 1).unwrap().factory;
    assert_eq!(f.definition().ports[0].also.as_deref(), Some("STROBE"));
    let sent = [0x3, 0xF, 0x0, 0xA, 0x5];
    for (lines, mask) in [(1, 0x1), (4, 0xF)] {
        let mut h = Host::new(HostOptions::default());
        let input = wire(bus(&sent, lines), None);
        let a = h.add("bus".into(), f.clone(), input, &[], vec![WHOLE]);
        let a = a.unwrap();
        while h.step().unwrap() {}
        assert_eq!(h.stopped(a), None);
        let read = h.store(a).items().values().map(|i| i.seqs[0].1[0].value);
        let read: Vec<u8> = read.collect();
        assert_eq!(read, sent.map(|w| w & mask), "{lines}");
    }
    let mut h = Host::new(HostOptions::default());
    let input = wire(bus(&sent, 2), None);
    let refused = h.add("bus".into(), f.clone(), input, &[], vec![WHOLE]);
    let why = refused.unwrap_err().to_string();
    assert!(why.contains("D takes 1 or 4 lines"), "{why}");
}

/// A module that keeps a digest of what goes over the boundary.
struct Listens(Arc<Compiled>, Arc<Mutex<Sha256>>);

struct Listened(Box<dyn Instance>, Arc<Mutex<Sha256>>);

impl Module for Listens {
    fn instance(&self) -> Result<Box<dyn Instance>, Fault> {
        let of = self.0.instance()?;
        Ok(Box::new(Listened(of, Arc::clone(&self.1))))
    }
}

impl Instance for Listened {
    fn call(&mut self, op: Op, input: &[u8], answer: &mut dyn FnMut(&[u8])) -> Result<(), Fault> {
        let all = &self.1;
        all.lock().unwrap().update(input);
        self.0.call(op, input, &mut |bytes| {
            all.lock().unwrap().update(bytes);
            answer(bytes);
        })
    }
}

/// A module built for another layout of these bytes would misread them, and nothing but the
/// version tells it apart. So where this fails and the module here didn't change, raise `ABI`: but
/// for a field added to the definitions with a default, which either side reads without the other's.
#[test]
fn the_bytes_of_the_boundary_are_those_of_its_version() {
    let compiled = Compiled::new(&meter(&module("faults", "faults.wasm")).unwrap()).unwrap();
    let all = Arc::new(Mutex::new(Sha256::new()));
    let listens = Listens(Arc::new(compiled), Arc::clone(&all));
    let faulty = external::decoders(Arc::new(listens), "x", silent())
        .unwrap()
        .remove(0);
    let mut h = Host::new(HostOptions::default());
    let settings = [("fault", Setting::Name("none".into()))];
    let input = wire(pulses(), None);
    h.add("one".into(), faulty, input, &settings, vec![WHOLE])
        .unwrap();
    while h.step().unwrap() {}
    let digest = all.lock().unwrap().clone().finalize();
    let digest: String = digest[..8].iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!((external::ABI, digest.as_str()), (2, "596c6de9e312a725"));
}

/// Whatever a module answers, its host doesn't panic, and goes on with what isn't stacked on it.
#[test]
fn garbled_answers_stop_a_decoder_and_nothing_else() {
    let compiled =
        Arc::new(Compiled::new(&meter(&module("reference", "reference.wasm")).unwrap()).unwrap());
    let seeds = std::env::var("SEEDS").ok().and_then(|s| s.parse().ok());
    let mut stops = std::collections::BTreeMap::new();
    for seed in 0..seeds.unwrap_or(400u64) {
        let of = Arc::clone(&compiled);
        let decoders = external::decoders(Arc::new(Garbles { of, seed }), "x", silent());
        let of = |name: &str| -> Factory {
            let all = decoders.as_ref().unwrap();
            all.iter()
                .find(|f| f.definition().name == name)
                .unwrap()
                .clone()
        };
        let mut r = fastrand::Rng::with_seed(seed);
        let sent: Vec<wires::T> = (0..40)
            .map(|_| match r.u8(..4) {
                0 => wires::ap_write(0x4, r.u32(..)),
                1 => wires::ap_read(0xC, r.u32(..)),
                2 => wires::dp_write(0x8, 0),
                _ => wires::dp_read(0xC, r.u32(..)),
            })
            .collect();
        let w = wires::wires(&wires::bits(&sent).0, 10);
        let mut h = Host::new(HostOptions::default());
        let mut names = ["bad", "on bad", "good", "bad on good", "last"].into_iter();
        let mut add = |f: Factory, input| {
            let name = names.next().unwrap().into();
            h.add(name, f, input, &[], vec![WHOLE]).unwrap()
        };
        use escapement_tickwave_decode::InputSpec::Upstream;
        let bad = add(of("ref/swd"), wire(w.clone(), None));
        let on_bad = add(of("ref/adiv5"), Upstream(bad));
        let good = add(swd::factory(), wire(w, None));
        let bad_on_good = add(of("ref/adiv5"), Upstream(good));
        let last = add(adiv5::adi_factory(), Upstream(good));
        let mut steps = 0;
        while h.step().unwrap() && steps < 10_000 {
            steps += 1;
            if steps % 5 == 0
                && let Ok(cut) = h.checkpoint(bad)
            {
                let _ = h.restore(&cut);
            }
        }
        assert!(steps < 10_000, "seed {seed} goes on for ever");
        for a in [bad, on_bad, bad_on_good] {
            let why = h.stopped(a).map(|s| match &s.why {
                StopReason::Broke(b) => format!("{b:?}"),
                StopReason::Item { .. } => "Item".into(),
                why => format!("{why:?}"),
            });
            *stops.entry(why).or_insert(0) += 1;
        }
        assert!(h.stopped(good).is_none() && h.stopped(last).is_none());
        assert!(h.finished(last).is_some());
    }
    println!("{stops:#?}");
}

#[test]
fn what_is_no_decoder_module_is_refused() {
    let load = |bytes: &[u8]| add(&mut Registry::default(), bytes, silent()).unwrap_err();
    assert!(matches!(load(b"\0asm"), Error::Compile(_)));
    let imports = wat(r#"(module (import "env" "now" (func (result i64))))"#);
    assert!(matches!(load(&imports), Error::Imports { name, .. } if name == "now"));
    let threads = wat("(module (memory 1 1 shared))");
    assert!(matches!(load(&threads), Error::Compile(_)));
    assert!(matches!(
        load(&wat("(module)")),
        Error::Lacks("tickwave_abi_2")
    ));
    let of = |abi: u32, call: &str, rest: &str| {
        wat(&format!(
            r#"(module (memory (export "memory") 1)
                (func (export "tickwave_abi_{abi}"))
                (func (export "tickwave_room") (param i32) (result i32) i32.const 0)
                (func (export "tickwave_call") (param i32 i32) (result i64) {call}) {rest})"#
        ))
    };
    assert!(matches!(
        load(&of(9, "i64.const 0", "")),
        Error::Boundary(9)
    ));
    let fuel = load(&of(
        external::ABI,
        "i64.const 0",
        r#"(global (export "tickwave_fuel") i64 i64.const 0)"#,
    ));
    assert!(matches!(fuel, Error::Compile(_)), "{fuel}");
    let past = load(&of(external::ABI, "i64.const -1", ""));
    assert!(
        matches!(past, Error::Load(LoadError::Fault(Fault::Failed(_)))),
        "{past}"
    );
    let none = load(&of(external::ABI, "i64.const 0", ""));
    assert!(
        matches!(none, Error::Load(LoadError::Definitions(_))),
        "{none}"
    );
    let starts = load(&of(
        external::ABI,
        "i64.const 0",
        "(func $f (loop $l (br $l))) (start $f)",
    ));
    assert!(
        matches!(starts, Error::Load(LoadError::Fault(Fault::Failed(_)))),
        "{starts}"
    );
    // Every way to run on: a loop, functions that call each other, and long copies.
    let long = [
        ("(loop $l (br $l)) unreachable", ""),
        (
            "(call $f (i32.const 40)) i64.const 0",
            "(func $f (param i32)
            (if (local.get 0) (then (call $f (i32.sub (local.get 0) (i32.const 1)))
                                    (call $f (i32.sub (local.get 0) (i32.const 1))))))",
        ),
        (
            "(drop (memory.grow (i32.const 1023))) (loop $l
            (memory.fill (i32.const 0) (i32.const 1) (i32.const 0x4000000)) (br $l)) unreachable",
            "",
        ),
    ];
    for (call, rest) in long {
        let e = load(&of(external::ABI, call, rest));
        assert!(
            matches!(e, Error::Load(LoadError::Fault(Fault::TooLong))),
            "{call}: {e}"
        );
    }

    // The bounds on what an instance takes hold for all its memories and tables together.
    let memories = load(&of(external::ABI, "i64.const 0", "(memory 1) (memory 1)"));
    assert!(matches!(memories, Error::Compile(_)), "{memories}");
    let grow = |t: &str| format!("(table.grow {t} (ref.null func) (i32.const 40000))");
    let both = format!("(i32.or {} {})", grow("$a"), grow("$b"));
    let call = format!("(if (i32.ge_s {both} (i32.const 0)) (then unreachable)) i64.const 0");
    let tables = "(table $a 0 funcref) (table $b 0 funcref)";
    let tables = load(&of(external::ABI, &call, tables));
    assert!(
        matches!(tables, Error::Load(LoadError::Definitions(_))),
        "{tables}"
    );

    let mut twice = Registry::default();
    let bytes = module("one-wire", "one_wire.wasm");
    add(&mut twice, &bytes, silent()).unwrap();
    let again = add(&mut twice, &bytes, silent()).unwrap_err();
    assert!(matches!(again, Error::There(..)), "{again}");
}

/// A module whose answers are changed on their way.
struct Garbles {
    of: Arc<Compiled>,
    seed: u64,
}

struct Garbled {
    of: Box<dyn Instance>,
    r: fastrand::Rng,
}

impl Module for Garbles {
    fn instance(&self) -> Result<Box<dyn Instance>, Fault> {
        Ok(Box::new(Garbled {
            of: self.of.instance()?,
            r: fastrand::Rng::with_seed(self.seed),
        }))
    }
}

impl Instance for Garbled {
    fn call(&mut self, op: Op, input: &[u8], answer: &mut dyn FnMut(&[u8])) -> Result<(), Fault> {
        let r = &mut self.r;
        self.of.call(op, input, &mut |bytes| {
            let mut bytes = bytes.to_vec();
            let gives = matches!(op, Op::Begin | Op::Read | Op::Items | Op::Cut | Op::Load);
            if gives && !bytes.is_empty() && r.u8(..) < 40 {
                for _ in 0..r.usize(1..4) {
                    // The head and the first items more than the rest.
                    let most = [bytes.len(), bytes.len().min(400)][r.usize(..2)];
                    let at = r.usize(..most);
                    match r.u8(..4) {
                        0 => bytes[at] = r.u8(..),
                        1 => bytes[at] ^= 1 << r.u8(..8),
                        2 => bytes[at] = 0xFF,
                        _ => bytes.truncate(at.max(1)),
                    }
                }
            }
            answer(&bytes);
        })
    }
}

/// A module built again takes the place of the one before it, for `put`; the same build again
/// leaves the decoders as they are.
#[test]
fn a_module_built_again_replaces_its_decoders() {
    let bytes = module("one-wire", "one_wire.wasm");
    let find = |r: &Registry| Arc::clone(r.find("example/one-wire", 1).unwrap().definition());
    let mut registry = Registry::default();
    add(&mut registry, &bytes, silent()).unwrap();
    let (first, n) = (find(&registry), registry.decoders.len());
    put(&mut registry, load(&bytes, silent()).unwrap());
    assert!(Arc::ptr_eq(&find(&registry), &first), "the same build");
    // A custom section, which changes its bytes alone.
    let again = [&bytes[..], &[0, 2, 1, b'x']].concat();
    put(&mut registry, load(&again, silent()).unwrap());
    assert_ne!(find(&registry).build, first.build);
    assert_eq!(registry.decoders.len(), n);
}
