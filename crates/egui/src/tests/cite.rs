//! A sidecar's aliases of decoded items as a decode view resolves them into markers: current from
//! the decode record, as an unbroken pass gives them; pending after a setting changes, then
//! current or missing once the pass has passed them; current from the record again, with no pass,
//! once the setting is set back. A marker keeps its label's row in every state.

use super::record::{
    MS, Opening, SPACING, View, cpu_cap, decoded, decoded_by, fixture, kept, open, opening_with,
    pace, peak_rss, stepped, view_with,
};
use crate::Window;
use crate::decode::cite::Cited;
use crate::decode::{DecodeOptions, Phase, Running};
use egui_kittest::Harness;
use escapement_tickwave_decode::recipe::Recipe;
use escapement_tickwave_decode::{Item, Setting, Tick, citation};
use escapement_tickwave_decoders::recipe::registry;
use escapement_tickwave_format::annotations::Annotation;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// SWD, with ADIv5 and its sessions stacked on it: one chain.
const TABLES: &str = r#"
[[decode]]
id = "swd"
decoder = "swd"
version = 1
label = "SWD"
inputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }

[[decode]]
id = "adi"
decoder = "adiv5"
version = 1
inputs = { transfers = { analysis = "swd" } }

[[decode]]
id = "sessions"
decoder = "swd-sessions"
version = 1
inputs = { transfers = { analysis = "swd" } }
"#;

/// `TABLES` with sessions split at pauses of 1 µs, not its default 20 ms.
fn short_pauses() -> String {
    let sessions = "inputs = { transfers = { analysis = \"swd\" } }\n";
    let at = TABLES.rfind(sessions).unwrap() + sessions.len();
    let mut s = TABLES.to_owned();
    s.insert_str(at, "settings = { pause = \"1 us\" }\n");
    s
}

/// A 1.1 hand-written file over `file`: `tables`, and an alias for each of `aliases`, its id,
/// citation and label.
fn sidecar(file: &[u8], tables: &str, aliases: &[(&str, &str, &str)]) -> String {
    let id = open(file.to_vec()).content_id().unwrap();
    let mut s = format!("format = \"tickwave-annotations/1.1\"\nrecording_id = \"{id}\"\n{tables}");
    for (id, cite, label) in aliases {
        s += &format!("\n[[annotation]]\nid = \"{id}\"\nref = \"{cite}\"\nlabel = \"{label}\"\n");
    }
    s
}

/// The analyses of `tables` over `file`, read with `sidecar`, bound on this thread.
fn bound(file: &[u8], tables: &str, sidecar: &str) -> Running {
    let open: Opening = opening_with(Arc::new(file.to_vec()), Some(sidecar.to_owned()));
    let recipe = Recipe::parse(tables).unwrap();
    Running::bind(&*open, &registry(), &recipe, &DecodeOptions::default()).unwrap()
}

/// Steps `r`'s host as its worker does until no cited item is pending, or with `whole`, until
/// nothing more runs; at most `steps` steps.
fn settle(r: &mut Running, whole: bool, steps: usize) {
    for _ in 0..steps {
        let ran = r.host.step().unwrap();
        r.after_step();
        let pending = r.cites.iter().any(|c| matches!(c.state, Cited::Pending(_)));
        if !ran || (!whole && !pending) {
            return;
        }
    }
}

fn states(r: &Running) -> Vec<Cited> {
    r.cites.iter().map(|c| c.state.clone()).collect()
}

/// The marker of a current state, and whether it came from the record.
fn current(state: &Cited) -> Option<(&Annotation, bool)> {
    match state {
        Cited::Current { marker, record } => Some((&**marker, *record)),
        _ => None,
    }
}

/// The fixture's citations: an SWD transfer and an SWD sessions transfer, each the first to start
/// past the checkpoint at 388.8 ms, the seventh of eight; the session; and an anchor no item has.
fn cited(file: &[u8]) -> Vec<(String, String, &'static str)> {
    let of = first_of(file, TABLES);
    vec![
        (
            "transfer".into(),
            of("swd", "transfer", 388_800_000),
            "an SWD transfer",
        ),
        (
            "member".into(),
            of("sessions", "transfer", 388_800_000),
            "a member of its group",
        ),
        (
            "session".into(),
            of("sessions", "session", 0),
            "the session",
        ),
        ("none".into(), "swd/transfer/123".into(), "no transfer"),
    ]
}

/// The citation of the first item of `analysis`'s `kind` to start past `from`, of a whole decode
/// of `file` with `tables`.
fn first_of(file: &[u8], tables: &str) -> impl Fn(&str, &str, Tick) -> String {
    let all = kept(file, tables);
    move |name: &str, kind: &str, from: Tick| {
        let a = all.index(name).unwrap();
        let schema = &all.definition(a).schema;
        let kind = schema.kind_id(kind).unwrap();
        let item: &Item = (all.store(a).items().values())
            .find(|i| i.id.kind == kind && i.start > from)
            .unwrap();
        citation(name, schema, &item.id)
    }
}

fn aliases<'a>(cited: &'a [(String, String, &'static str)]) -> Vec<(&'a str, &'a str, &'a str)> {
    (cited.iter())
        .map(|(id, cite, label)| (id.as_str(), cite.as_str(), *label))
        .collect()
}

/// A transfer and a sessions transfer past several of the record's checkpoints, and a session,
/// are current from the record at once, the chain held and no pass run; an anchor no item has is
/// missing. Each marker is what an unbroken pass from the start gives: span, label, read through
/// the transfer's link to its group, channels, measure and values.
#[test]
fn a_cited_item_past_several_checkpoints_is_current_from_the_record_as_the_pass_gives_it() {
    let swd = fixture("identify-swd.tickwave");
    let with = decoded(&swd, TABLES, SPACING);
    let cited = cited(&swd);
    let hand = sidecar(&swd, TABLES, &aliases(&cited));
    let mut r = bound(&with, TABLES, &hand);
    settle(&mut r, false, 100_000);
    let root = r.lanes[0].id;
    assert!(
        r.held(0) && r.host.consumed(root) == Tick::MIN,
        "no pass ran"
    );
    let from_record = states(&r);
    let mut p = bound(&swd, TABLES, &hand);
    settle(&mut p, true, 10_000_000);
    let from_pass = states(&p);
    for (k, (id, cite, _)) in cited.iter().enumerate().take(3) {
        let (a, record) =
            current(&from_record[k]).unwrap_or_else(|| panic!("{id}: {:?}", from_record[k]));
        assert!(record, "{id}: from the record");
        let (b, record) =
            current(&from_pass[k]).unwrap_or_else(|| panic!("{id}: {:?}", from_pass[k]));
        assert!(!record, "{id}: from the pass");
        assert_eq!(a, b, "{id} ({cite}): the record's and the pass's");
        assert!(
            a.label.as_deref().unwrap().starts_with(cited[k].2),
            "{id}: {:?}",
            a.label
        );
    }
    let member = current(&from_record[1]).unwrap().0;
    assert!(
        member.label.as_deref().unwrap().contains("(one of "),
        "{:?}",
        member.label
    );
    for states in [&from_record, &from_pass] {
        assert!(matches!(&states[3], Cited::Missing(_)), "{:?}", states[3]);
    }
}

/// A setting changed on the cited items' chain leaves them pending while the pass with the new
/// settings runs from the start, then current from it; set back, they are current from the
/// record again, the chain held at its start with no pass run, as they were.
#[test]
fn a_setting_changed_makes_a_cited_item_pending_then_current_from_the_pass_and_set_back_from_the_record()
 {
    let swd = fixture("identify-swd.tickwave");
    let with = decoded(&swd, TABLES, SPACING);
    let cited = cited(&swd);
    let hand = sidecar(&swd, TABLES, &aliases(&cited));
    let mut r = bound(&with, TABLES, &hand);
    settle(&mut r, false, 100_000);
    let before = states(&r);
    let changed = Recipe::parse(&TABLES.replace(
        "SWDIO = \"SWDIO\" }\n",
        "SWDIO = \"SWDIO\" }\nsettings = { turnaround = 2 }\n",
    ))
    .unwrap();
    r.rebind(0, &[("turnaround".into(), Setting::Int(2))])
        .unwrap();
    r.reread(&changed, &[0]);
    let now = states(&r);
    for (k, state) in now.iter().enumerate().take(3) {
        assert!(
            matches!(state, Cited::Pending(_)),
            "{}: {state:?}",
            cited[k].0
        );
    }
    assert!(!r.held(0));
    settle(&mut r, false, 10_000_000);
    for (k, state) in states(&r).iter().enumerate().take(3) {
        match state {
            Cited::Current { record, .. } => assert!(!record, "{}", cited[k].0),
            other => panic!("{}: {other:?}", cited[k].0),
        }
    }
    let back = Recipe::parse(TABLES).unwrap();
    r.rebind(0, &[]).unwrap();
    r.reread(&back, &[0]);
    settle(&mut r, false, 100_000);
    assert_eq!(states(&r), before, "current from the record again");
    let root = r.lanes[0].id;
    assert!(
        r.held(0) && r.host.consumed(root) == Tick::MIN,
        "with no pass"
    );
}

/// The aliases `take_changed` says may have changed, each built with `alias_at` into a copy of
/// the aliases as first built, keep the copy what `cited_markers`, `cited_lines` and `aliased`
/// give after every step: through a pass, from the record, and after a setting changes and is set
/// back. Over a pass each alias is built a few times, not once a step.
#[test]
fn the_aliases_taken_as_changed_keep_a_copy_exact_and_each_is_built_a_few_times_a_pass() {
    let swd = fixture("identify-swd.tickwave");
    let all = kept(&swd, TABLES);
    let a = all.index("swd").unwrap();
    let schema = &all.definition(a).schema;
    let kind = schema.kind_id("transfer").unwrap();
    let every: Vec<String> = (all.store(a).items().values())
        .filter(|i| i.id.kind == kind)
        .map(|i| citation("swd", schema, &i.id))
        .collect();
    let ids: Vec<String> = (0..50).map(|i| format!("cited-{i}")).collect();
    let spread = every.iter().step_by(every.len() / 50);
    let cited: Vec<(&str, &str, &str)> = (ids.iter().zip(spread))
        .map(|(id, c)| (id.as_str(), c.as_str(), "cited"))
        .collect();
    let hand = sidecar(&swd, TABLES, &cited);
    let changed = TABLES.replace(
        "SWDIO = \"SWDIO\" }\n",
        "SWDIO = \"SWDIO\" }\nsettings = { turnaround = 2 }\n",
    );
    for (file, what) in [
        (swd.clone(), "the pass"),
        (decoded(&swd, TABLES, SPACING), "the record"),
    ] {
        let mut r = bound(&file, TABLES, &hand);
        let whole = |r: &Running| (r.cited_markers(), r.cited_lines(), r.aliased());
        let mut copy = whole(&r);
        r.take_changed();
        // Steps `r` until nothing more runs, taking what changed into `copy` after each step: the
        // steps, and the aliases built.
        let settle = |r: &mut Running, copy: &mut (Vec<_>, Vec<_>, Vec<_>), when: &str| {
            let mut built = 0;
            for step in 0.. {
                let ran = r.host.step().unwrap();
                r.after_step();
                for i in r.take_changed() {
                    let (marker, line, aliased) = r.alias_at(i).unwrap();
                    (copy.0[i], copy.1[i], copy.2[i]) = (marker, line, aliased);
                    built += 1;
                }
                assert_eq!(*copy, whole(r), "{what}, {when}, step {step}");
                if !ran {
                    return (step, built);
                }
            }
            unreachable!()
        };
        let (steps, built) = settle(&mut r, &mut copy, "bound");
        assert!(
            built <= 3 * cited.len() && steps > 20,
            "{what}: {built} built over {steps} steps"
        );
        for (tables, settings) in [
            (
                changed.as_str(),
                vec![("turnaround".into(), Setting::Int(2))],
            ),
            (TABLES, vec![]),
        ] {
            r.rebind(0, &settings).unwrap();
            r.reread(&Recipe::parse(tables).unwrap(), &[0]);
            settle(&mut r, &mut copy, tables);
        }
    }
}

/// Sessions split at pauses of 1 µs: one that starts past several of the record's checkpoints
/// is current from it. With the pause set to its default, 20 ms, the session before takes it in,
/// so it is pending while the pass with that pause runs, then missing once the pass has passed
/// its anchor, while the session that takes it in is still open and the pass not finished. Set to
/// 1 µs again, it is current from the record, with no pass.
#[test]
fn a_cited_item_a_changed_setting_takes_away_is_missing_once_the_pass_passes_it() {
    let swd = fixture("identify-swd.tickwave");
    let short = short_pauses();
    let with = decoded(&swd, &short, SPACING);
    let late = first_of(&swd, &short)("sessions", "session", 388_800_000);
    let hand = sidecar(&swd, &short, &[("late", &late, "a late session")]);
    let mut r = bound(&with, &short, &hand);
    settle(&mut r, false, 100_000);
    let before = states(&r);
    assert!(
        matches!(current(&before[0]), Some((_, true))),
        "{late}: {:?}",
        before[0]
    );
    let k = (r.lanes.iter())
        .position(|l| r.host.name(l.id) == "sessions")
        .unwrap();
    let root = r.lanes[k].root;
    r.rebind(k, &[]).unwrap();
    r.reread(&Recipe::parse(TABLES).unwrap(), &[root]);
    assert!(
        matches!(states(&r)[0], Cited::Pending(_)),
        "{:?}",
        states(&r)
    );
    settle(&mut r, false, 10_000_000);
    assert!(
        matches!(states(&r)[0], Cited::Missing(_)),
        "{:?}",
        states(&r)
    );
    assert!(
        r.host.finished(r.lanes[k].id).is_none(),
        "missing before the pass finished"
    );
    let pause = Setting::Time(escapement_tickwave_decode::Time::us(1));
    r.rebind(k, &[("pause".into(), pause)]).unwrap();
    r.reread(&Recipe::parse(&short).unwrap(), &[root]);
    settle(&mut r, false, 100_000);
    assert_eq!(states(&r), before, "current from the record again");
    let wire = r.lanes[root].id;
    assert!(
        r.held(root) && r.host.consumed(wire) == Tick::MIN,
        "with no pass"
    );
}

/// A clock on SWCLK: its kinds all summary kinds.
const CLOCK: &str = r#"
[[decode]]
id = "clock"
decoder = "clock"
version = 1
inputs = { clock = "SWCLK" }
"#;

/// A cited clock session, of a chain of summaries alone, without a record: pending until the
/// pass has handed it over closed, then current from the pass, the marker the record gives; an
/// anchor no session has is missing once the pass has started past it.
#[test]
fn a_cited_summary_of_a_chain_of_summaries_alone_resolves_from_the_pass() {
    let swd = fixture("identify-swd.tickwave");
    let session = first_of(&swd, CLOCK)("clock", "session", 0);
    let cited = [
        ("session", session.as_str(), "the session"),
        ("none", "clock/session/123", "none"),
    ];
    let hand = sidecar(&swd, CLOCK, &cited);
    let mut r = bound(&swd, CLOCK, &hand);
    r.after_step();
    assert!(
        states(&r).iter().all(|s| matches!(s, Cited::Pending(_))),
        "{:?}",
        states(&r)
    );
    settle(&mut r, false, 10_000_000);
    let from_pass = states(&r);
    let (a, record) = current(&from_pass[0]).unwrap_or_else(|| panic!("{:?}", from_pass[0]));
    assert!(!record, "from the pass");
    assert!(
        matches!(&from_pass[1], Cited::Missing(_)),
        "{:?}",
        from_pass[1]
    );
    assert!(
        r.host.kept(r.lanes[0].id).is_none() && r.chains[0].drawn.is_none(),
        "no checkpoints, no window"
    );
    let mut w = bound(&decoded(&swd, CLOCK, SPACING), CLOCK, &hand);
    settle(&mut w, false, 100_000);
    let from_record = states(&w);
    let (b, record) = current(&from_record[0]).unwrap_or_else(|| panic!("{from_record:?}"));
    assert!(record, "from the record");
    assert_eq!(a, b, "the pass's and the record's");
}

/// A sidecar citing an analysis the view doesn't decode: its marker is missing, and says why.
/// Once the decoder dialog adds the analysis under the id the sidecar names, the marker resolves
/// from the pass.
#[test]
fn a_cited_item_of_an_analysis_added_in_the_decoder_dialog_resolves() {
    let swd = fixture("identify-swd.tickwave");
    let tables = TABLES
        .replace("id = \"sessions\"", "id = \"swd-sessions\"")
        .replace(
            "[[decode]]\nid = \"adi\"\ndecoder = \"adiv5\"\nversion = 1\ninputs = { transfers = { analysis = \"swd\" } }\n\n",
            "",
        );
    let session = first_of(&swd, &tables)("swd-sessions", "session", 0);
    let hand = sidecar(&swd, &tables, &[("session", &session, "the session")]);
    let only = tables[..tables.find("\n[[decode]]\nid = \"swd-sessions\"").unwrap()].to_owned();
    let bytes: Arc<dyn escapement_tickwave_view::Bytes> = Arc::new(Arc::<[u8]>::from(&swd[..]));
    let mut h = view_with(bytes, Some(hand), &only, &["SWCLK", "SWDIO"], 0..MS, 1400.0);
    let state = |v: &View| {
        let g = v.decode.lock();
        match &g.phase {
            Phase::Running(r) => Some(r.cites[0].state.clone()),
            _ => None,
        }
    };
    stepped(&mut h, "bound", |v| state(v).is_some());
    let Some(Cited::Missing(why)) = state(h.state()) else {
        panic!("{:?}", state(h.state()))
    };
    assert!(why.contains("\"swd-sessions\" isn't decoded"), "{why}");
    // The add list says where it stands, as adding its decoder resolves it.
    {
        use egui_kittest::kittest::Queryable;
        super::from_host(&mut h, "Add decoder…");
        assert!(h.query_by_label_contains("missing, ").is_some());
        h.key_press(egui::Key::Escape);
        h.run_steps(2);
    }
    super::add_from_list(&mut h, "SWD sessions on SWD");
    let ids: Vec<String> = (h.state().decode.recipe().analyses.iter())
        .map(|a| a.id.clone())
        .collect();
    assert_eq!(ids, ["swd", "swd-sessions"]);
    stepped(&mut h, "the session current from the pass", |v| {
        matches!(state(v), Some(Cited::Current { record: false, .. }))
    });
}

/// Resting the pointer at a cited note's anchor, in the lane of notes, shows its label and where it
/// stands: current from the record, then, once a setting changes, pending, or current from the
/// pass where the pass has got there while the pointer rests. Further off, nothing.
#[test]
fn the_pointer_resting_on_a_cited_note_says_where_it_stands() {
    let swd = fixture("identify-swd.tickwave");
    let with = decoded(&swd, TABLES, SPACING);
    let cited = cited(&swd);
    let hand = sidecar(&swd, TABLES, &aliases(&cited[..1]));
    let bytes: Arc<dyn escapement_tickwave_view::Bytes> = Arc::new(Arc::<[u8]>::from(&with[..]));
    let window = 388 * MS..390 * MS;
    let mut h = view_with(
        bytes,
        Some(hand),
        TABLES,
        &["SWCLK", "SWDIO"],
        window,
        1400.0,
    );
    let state = |v: &View| {
        let g = v.decode.lock();
        match &g.phase {
            Phase::Running(r) => Some(r.cites[0].state.clone()),
            _ => None,
        }
    };
    stepped(&mut h, "the cited item current", |v| {
        matches!(state(v), Some(Cited::Current { .. }))
    });
    let place = |name: &str, h: &Harness<'_, View>| {
        (h.output().shapes.iter()).find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with(name) && t.pos.x < 1000.0 => {
                Some(t.pos)
            }
            _ => None,
        })
    };
    // A note's label starts 4 points right of its anchor, at its sub-lane's top.
    let label = place("an SWD transfer", &h).expect("its label");
    let (x, y) = (label.x - 4.0, label.y + 4.0);
    let width = (h.output().shapes.iter())
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.pos == label => Some(t.galley.size().x),
            _ => None,
        })
        .expect("its label");
    let row = place("SWCLK", &h).expect("the first row's name").y + 4.0;
    let rest = |h: &mut Harness<'_, View>, x: f32, y: f32| {
        h.event(egui::Event::PointerMoved(egui::pos2(x, y)));
        for _ in 0..60 {
            h.step();
        }
    };
    let said = |h: &Harness<'_, View>, part: &str| -> Vec<String> {
        (h.output().shapes.iter())
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().contains(part) => {
                    Some(t.galley.text().to_owned())
                }
                _ => None,
            })
            .collect()
    };
    let cite = &cited[0].1;
    // At its anchor, then at its label's far end.
    for at in [x + 1.0, label.x + width - 2.0] {
        rest(&mut h, at, y);
        let now = said(&h, &format!("{cite}: current, from the decode record"));
        assert_eq!(now.len(), 1, "{now:?} at {at}");
        assert!(now[0].starts_with("an SWD transfer: "), "{now:?}");
    }
    // Over the rows, or further off in the lane, nothing.
    rest(&mut h, x + 1.0, row);
    assert!(said(&h, &format!("{cite}: ")).is_empty());
    rest(&mut h, x - 10.0, y);
    assert!(said(&h, &format!("{cite}: ")).is_empty());
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "2")]);
    assert!(matches!(state(h.state()), Some(Cited::Pending(_))));
    rest(&mut h, x + 1.0, y);
    let now = said(&h, &format!("{cite}: "));
    let changed = [
        format!("{cite}: pending, "),
        format!("{cite}: current, from the pass with these settings"),
    ];
    assert!(
        now.len() == 1 && changed.iter().any(|c| now[0].contains(c.as_str())),
        "{now:?}"
    );
}

/// Reads its clock a millisecond a turn and writes where it is. Every 100 ms, two summaries lie
/// over the first 10 ms: a tick, anchored at its start, and a mark, anchored 20 ms in, past its
/// end, which the host allows. And a span, no summary, lies from 50 ms to 55 ms, anchored at its
/// start: fifty times as long as a view's derive window.
struct Marks {
    at: Tick,
}

impl escapement_tickwave_decode::Decoder for Marks {
    fn turn(
        &mut self,
        ex: &mut escapement_tickwave_decode::Exchange<'_>,
    ) -> escapement_tickwave_decode::Pause {
        use escapement_tickwave_decode::{Id, KindId, Pause, Request, Status};
        if let Some(w) = ex.reply() {
            let upto = w.end.map_or(w.upto, |e| e.min(w.upto));
            let first = w.from.div_euclid(MS) * MS;
            for t in (first..upto).step_by(MS as usize).filter(|&t| t >= w.from) {
                let at = t - t % (100 * MS);
                let (tick, mark) = (Id::new(KindId(0), at), Id::new(KindId(1), at + 20 * MS));
                let span = Id::new(KindId(2), at + 50 * MS);
                match t % (100 * MS) {
                    0 => {
                        ex.out.open(tick, None, t);
                        ex.out.open(mark, None, t);
                    }
                    x if x == 10 * MS => {
                        ex.out.close(tick, t, Status::Complete);
                        ex.out.close(mark, t, Status::Complete);
                    }
                    x if x == 50 * MS => ex.out.open(span, None, t),
                    x if x == 55 * MS => ex.out.close(span, t, Status::Complete),
                    _ => {}
                }
            }
            self.at = w.upto;
            ex.frontier(w.upto);
            if let Some(end) = w.end {
                ex.finish(end);
                return Pause::Finished;
            }
        }
        ex.request(Request::Window {
            from: self.at,
            upto: self.at + MS,
        });
        Pause::Input
    }

    fn save(&self) -> Option<Box<dyn escapement_tickwave_decode::Decoder>> {
        Some(Box::new(Marks { at: self.at }))
    }

    fn write_state(&self, out: &mut Vec<u8>) -> bool {
        out.extend(self.at.to_le_bytes());
        true
    }
}

/// `Marks` on SWCLK.
const MARKS: &str = r#"
[[decode]]
id = "marks"
decoder = "marks"
version = 1
inputs = { clock = "SWCLK" }
"#;

fn marks_registry() -> escapement_tickwave_decode::recipe::Registry {
    use escapement_tickwave_decode::recipe::{Entry, Registry};
    use escapement_tickwave_decode::{Decoder, Definition, KindDecl, Schema, StateError};
    let schema = Schema::new(vec![
        KindDecl::new("tick").as_summary(),
        KindDecl::new("mark").as_summary(),
        KindDecl::new("span"),
    ])
    .with_open_at_most(2);
    let def = Definition::new("marks", 1, schema)
        .with_versions(1, 1)
        .with_ports(["clock"]);
    let entry = Entry::new(Arc::new(def), "Marks", |_| {
        Box::new(|_, local| {
            Box::new(Marks {
                at: local.unwrap_or(0),
            })
        })
    })
    .with_restorer(|_| {
        Box::new(|_, bytes: &[u8]| match <[u8; 8]>::try_from(bytes) {
            Ok(b) => Ok(Box::new(Marks {
                at: Tick::from_le_bytes(b),
            }) as Box<dyn Decoder>),
            Err(_) => Err(StateError::new("not a marks state")),
        })
    });
    Registry {
        decoders: vec![entry],
        presets: vec![],
    }
}

/// A span, no summary, past several of the record's checkpoints and many times as long as the
/// view's derive window: open at that window's end, it is derived again over windows twice as
/// long until it closes, and is current from the record, its whole span right, the chain held
/// and no pass run.
#[test]
fn a_cited_item_longer_than_the_derive_window_is_current_from_the_record() {
    use crate::decode::Record;
    let swd = fixture("identify-swd.tickwave");
    let open_rec = open(swd.clone());
    let registry = marks_registry();
    let cite = format!("marks/span/{}", 350 * MS);
    let hand = sidecar(&swd, MARKS, &[("span", &cite, "a span")]);
    // Marks does little work a turn: a checkpoint every few units puts several before it.
    let with = decoded_by(&swd, MARKS, 16, &registry);
    let open: Opening = opening_with(Arc::new(with), Some(hand));
    let recipe = Recipe::parse(MARKS).unwrap();
    let mut r = Running::bind(&*open, &registry, &recipe, &DecodeOptions::default()).unwrap();
    let root = r.lanes[0].id;
    let Record::Read { reading, .. } = &r.record else {
        panic!("the record read")
    };
    let at = reading
        .latest_at(root, 350 * MS - 1)
        .expect("a checkpoint before it");
    assert!(at.index >= 2, "past several checkpoints: {}", at.index);
    let window = escapement_tickwave_decode::recipe::window(&open_rec);
    assert!(5 * MS > 10 * window, "longer than the window, {window}");
    settle(&mut r, false, 100_000);
    let s = states(&r);
    let Some((marker, true)) = current(&s[0]) else {
        panic!("{:?}", s[0])
    };
    assert_eq!((marker.start, marker.end), (350 * MS, Some(355 * MS)));
    assert!(
        r.held(0) && r.host.consumed(root) == Tick::MIN,
        "no pass ran"
    );
}

/// `plan_cites` plans bytes for an alias exactly where the next step's `cite` starts its derive:
/// past the record's first checkpoint, for an alias or a watched citation, the chain held or its
/// pass running; before it, on a chain held at its start, for an item or an anchor no item has.
/// Neither before it on a chain whose pass runs, for a summary the record holds, an alias of an
/// analysis the view doesn't decode or on a chain the record doesn't hold, one deriving, or one
/// resolved.
#[test]
fn an_aliass_bytes_are_planned_exactly_where_its_derive_starts() {
    use crate::decode::Record;
    let swd = fixture("identify-swd.tickwave");
    // Checkpoints twice as far apart as `SPACING`'s: the first comes after the first transfer.
    let with = decoded(&swd, TABLES, 2 * SPACING);
    let of = first_of(&swd, TABLES);
    let (past, early) = (of("swd", "transfer", 388_800_000), of("swd", "transfer", 0));
    let summary = of("sessions", "session", 0);
    // A sidecar's table the view doesn't decode, and an item of it.
    let with_clock = format!("{TABLES}{CLOCK}");
    let clock = first_of(&swd, CLOCK)("clock", "session", 0);
    let turnaround = TABLES.replace(
        "SWDIO = \"SWDIO\" }\n",
        "SWDIO = \"SWDIO\" }\nsettings = { turnaround = 2 }\n",
    );
    // As a host that fetches what the derives read first binds: no alias resolved yet.
    let options = DecodeOptions {
        cite_on_bind: false,
        ..DecodeOptions::default()
    };
    let bind_as = |tables: &str, decoded: &str, cite: Option<&str>| {
        let aliases: Vec<_> = cite.map(|c| ("cited", c, "cited")).into_iter().collect();
        let hand = sidecar(&swd, tables, &aliases);
        let open: Opening = opening_with(Arc::new(with.clone()), Some(hand));
        let recipe = Recipe::parse(decoded).unwrap();
        Running::bind(&*open, &registry(), &recipe, &options).unwrap()
    };
    let bind = |tables: &str, cite: Option<&str>| bind_as(tables, tables, cite);
    // Whether `plan_cites` plans any bytes, and whether the next step's `cite` starts a derive
    // for the last alias: a window chain it wasn't deriving in before.
    let planned_started = |r: &mut Running| {
        let planned = !r.plan_cites().unwrap().is_empty();
        let before = r.cites.last().unwrap().deriving_window();
        r.host.step().unwrap();
        r.after_step();
        let after = r.cites.last().unwrap().deriving_window();
        (planned, after.is_some() && after != before)
    };
    let mut rows = vec![];
    let mut r = bind(TABLES, Some(&past));
    rows.push(("past the first checkpoint", true, planned_started(&mut r)));
    rows.push(("deriving", false, planned_started(&mut r)));
    settle(&mut r, false, 100_000);
    assert!(
        matches!(current(&states(&r)[0]), Some((_, true))),
        "{:?}",
        states(&r)
    );
    rows.push(("current from the record", false, planned_started(&mut r)));
    let mut r = bind(TABLES, None);
    assert!(r.watch(&past));
    rows.push(("watched, past it", true, planned_started(&mut r)));
    let mut r = bind(TABLES, Some(&past));
    r.host.hold(r.lanes[0].id, false).unwrap();
    rows.push(("past it, the pass running", true, planned_started(&mut r)));
    let mut r = bind(TABLES, Some(&early));
    let Record::Read { reading, .. } = &r.record else {
        panic!("the record reads")
    };
    let first = reading.checkpoints(r.lanes[0].id).unwrap()[0]
        .entry
        .consumed;
    let anchor = r.find(&early).unwrap().1.anchor;
    assert!(
        anchor < first,
        "{early} before the first checkpoint, at {first}"
    );
    rows.push(("before it, the chain held", true, planned_started(&mut r)));
    let mut r = bind(TABLES, Some(&early));
    r.host.hold(r.lanes[0].id, false).unwrap();
    rows.push((
        "before it, the pass running",
        false,
        planned_started(&mut r),
    ));
    let mut r = bind(TABLES, Some("swd/transfer/123"));
    rows.push(("before it, no item there", true, planned_started(&mut r)));
    settle(&mut r, false, 100_000);
    assert!(
        matches!(states(&r)[0], Cited::Missing(_)),
        "{:?}",
        states(&r)
    );
    rows.push(("missing", false, planned_started(&mut r)));
    let mut r = bind(TABLES, Some(&summary));
    rows.push(("a summary the record holds", false, planned_started(&mut r)));
    let mut r = bind_as(&with_clock, TABLES, Some(&clock));
    rows.push(("an analysis not decoded", false, planned_started(&mut r)));
    let mut r = bind(&turnaround, Some(&past));
    rows.push((
        "a chain the record doesn't hold",
        false,
        planned_started(&mut r),
    ));
    let got: Vec<_> = rows.iter().map(|&(case, _, got)| (case, got)).collect();
    let want: Vec<_> = rows.iter().map(|&(case, d, _)| (case, (d, d))).collect();
    assert_eq!(got, want, "(planned, started)");
}

/// A summary that doesn't hold its anchor is missing, from the record, saying so, as `annotations
/// check` has it; a tick beside it, which does, is current. From a pass, which keeps only an item
/// that holds a cited anchor, the mark is missing too.
#[test]
fn a_cited_summary_that_does_not_hold_its_anchor_is_missing() {
    let swd = fixture("identify-swd.tickwave");
    let registry = marks_registry();
    let cited = [
        ("tick", format!("marks/tick/{}", 100 * MS), "a tick"),
        ("mark", format!("marks/mark/{}", 120 * MS), "a mark"),
    ];
    let aliases: Vec<(&str, &str, &str)> = (cited.iter())
        .map(|(id, cite, label)| (*id, cite.as_str(), *label))
        .collect();
    let hand = sidecar(&swd, MARKS, &aliases);
    let recipe = Recipe::parse(MARKS).unwrap();
    let options = DecodeOptions::default();
    let with = decoded_by(&swd, MARKS, SPACING, &registry);
    let open: Opening = opening_with(Arc::new(with), Some(hand.clone()));
    let mut r = Running::bind(&*open, &registry, &recipe, &options).unwrap();
    settle(&mut r, false, 100_000);
    let s = states(&r);
    assert!(matches!(current(&s[0]), Some((_, true))), "{:?}", s[0]);
    let why = format!(
        "the item there doesn't hold its anchor: it lies over {}..{} of its timeline",
        100 * MS,
        110 * MS
    );
    assert_eq!(s[1], Cited::Missing(why));
    let open: Opening = opening_with(Arc::new(swd), Some(hand));
    let mut p = Running::bind(&*open, &registry, &recipe, &options).unwrap();
    settle(&mut p, true, 10_000_000);
    let s = states(&p);
    assert!(matches!(current(&s[0]), Some((_, false))), "{:?}", s[0]);
    assert!(matches!(s[1], Cited::Missing(_)), "{:?}", s[1]);
}

/// The host's words for an empty lane wait, as the web's do, for no alias a decode resolves to lie
/// on a channel shown, wherever its anchor: with one there, none in its window or in a window
/// without it, though no marker lies on the channels shown. Dropped from the sidecar, the words.
#[test]
fn a_cited_note_on_a_channel_shown_keeps_the_hosts_words_away_from_every_window() {
    let words = "No annotations on the channels shown";
    let swd = fixture("identify-swd.tickwave");
    let with = decoded(&swd, TABLES, SPACING);
    let cited = cited(&swd);
    // A marker on SWDIO, which isn't shown: the lane shows, and no marker lies on SWCLK.
    let elsewhere = r#"
[[annotation]]
id = "on-swdio"
start = 389_000_000
label = "on SWDIO"
channels = ["SWDIO"]
"#;
    let shown = |aliased: usize| {
        let hand = sidecar(&swd, TABLES, &aliases(&cited[..aliased])) + elsewhere;
        let bytes: Arc<dyn escapement_tickwave_view::Bytes> =
            Arc::new(Arc::<[u8]>::from(&with[..]));
        let window = 388 * MS..390 * MS;
        let mut h = view_with(bytes, Some(hand), TABLES, &["SWCLK"], window, 1400.0);
        h.state_mut().empty_notes = Some(words);
        h
    };
    let texts = |h: &Harness<'_, View>| super::texts_of(&h.output().shapes);
    let said = |h: &Harness<'_, View>| texts(h).iter().any(|t| t == words);
    let anywhere =
        |h: &Harness<'_, View>| (h.state().viewer.answer()).and_then(|a| a.markers.notes_anywhere);
    let until =
        |h: &mut Harness<'_, View>, what: &str, done: &dyn Fn(&Harness<'_, View>) -> bool| {
            let t = Instant::now();
            while !done(h) {
                assert!(t.elapsed() < Duration::from_secs(10), "{what}");
                h.step();
                std::thread::sleep(Duration::from_millis(1));
            }
        };
    // Without the alias, the words.
    let mut h = shown(0);
    until(&mut h, "the words", &|h| said(h));
    assert_eq!(anywhere(&h), Some(false));
    // With it, current and drawn in its window: none.
    let mut h = shown(1);
    let current = |v: &View| {
        let g = v.decode.lock();
        matches!(&g.phase, Phase::Running(r) if matches!(r.cites[0].state, Cited::Current { .. }))
    };
    stepped(&mut h, "the cited item current", current);
    h.run_steps(2);
    assert_eq!(anywhere(&h), Some(false));
    let drawn = texts(&h);
    assert!(
        drawn.iter().any(|t| t.starts_with("an SWD transfer")),
        "{drawn:?}"
    );
    assert!(!said(&h), "{drawn:?}");
    // In a window without it, the answer for it in: none still.
    h.state_mut().state.window = Window::At(0..MS);
    let asked =
        |h: &Harness<'_, View>| (h.state().viewer.answer()).is_some_and(|a| a.window == (0..MS));
    until(&mut h, "the answer for 0..1 ms", &asked);
    h.run_steps(5);
    assert_eq!(anywhere(&h), Some(false));
    assert!(!said(&h), "{:?}", texts(&h));
}

/// The lane lays out the cited notes and the recording's own in time order: the cited transfer,
/// first, takes the first sub-lane, and a marker after it the one free longest, the second.
#[test]
fn a_cited_note_and_a_marker_after_it_take_sub_lanes_in_time_order() {
    let swd = fixture("identify-swd.tickwave");
    let with = decoded(&swd, TABLES, SPACING);
    let cited = cited(&swd);
    let mut hand = sidecar(&swd, TABLES, &aliases(&cited[..1]));
    hand += "\n[[annotation]]\nid = \"later\"\nstart = 389_700_000\nlabel = \"later\"\n";
    let bytes: Arc<dyn escapement_tickwave_view::Bytes> = Arc::new(Arc::<[u8]>::from(&with[..]));
    let mut h = view_with(
        bytes,
        Some(hand),
        TABLES,
        &["SWCLK", "SWDIO"],
        388 * MS..390 * MS,
        1400.0,
    );
    let current = |v: &View| {
        let g = v.decode.lock();
        matches!(&g.phase, Phase::Running(r) if matches!(r.cites[0].state, Cited::Current { .. }))
    };
    stepped(&mut h, "the cited item current", current);
    h.run_steps(2);
    let at = |h: &Harness<'_, View>, words: &str| {
        (h.output().shapes.iter()).find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with(words) => Some(t.pos),
            _ => None,
        })
    };
    let (cited, later) = (at(&h, "an SWD transfer"), at(&h, "later"));
    assert!(
        cited
            .zip(later)
            .is_some_and(|(c, l)| c.y < l.y && c.x < l.x),
        "{cited:?} and {later:?}"
    );
}

/// A click on a cited note's label says which by the alias's id, with no cursor, over the item's
/// span, and shows it: the window a quarter of the span either side, the note focused.
#[test]
fn a_click_on_a_cited_note_says_which_with_no_cursor() {
    let swd = fixture("identify-swd.tickwave");
    let with = decoded(&swd, TABLES, SPACING);
    let cited = cited(&swd);
    let hand = sidecar(&swd, TABLES, &aliases(&cited[..1]));
    let bytes: Arc<dyn escapement_tickwave_view::Bytes> = Arc::new(Arc::<[u8]>::from(&with[..]));
    let mut h = view_with(
        bytes,
        Some(hand),
        TABLES,
        &["SWCLK", "SWDIO"],
        388 * MS..390 * MS,
        1400.0,
    );
    let current = |v: &View| {
        let g = v.decode.lock();
        matches!(&g.phase, Phase::Running(r) if matches!(r.cites[0].state, Cited::Current { .. }))
    };
    stepped(&mut h, "the cited item current", current);
    h.run_steps(2);
    let label = (h.output().shapes.iter())
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("an SWD transfer") => {
                Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
            }
            _ => None,
        })
        .expect("its label");
    h.event(egui::Event::PointerMoved(label.center()));
    h.step();
    super::button(&mut h, label.center(), true);
    super::button(&mut h, label.center(), false);
    let c = h.state().clicked_note.clone().expect("a note clicked");
    assert_eq!((c.id.as_str(), c.cursor), ("transfer", None));
    let span = c.span;
    assert!(
        span.start >= 388 * MS && span.end > span.start && span.end <= 390 * MS,
        "{span:?}"
    );
    assert_eq!(h.state().state.note.as_deref(), Some("transfer"));
    let quarter = (span.end - span.start) / 4;
    let Window::At(w) = h.state().state.window.clone() else {
        panic!("a window of its own");
    };
    assert!(
        (w.start - (span.start - quarter)).abs() <= 1 && (w.end - (span.end + quarter)).abs() <= 1,
        "{w:?} about {span:?}"
    );
}

/// The cited note draws its label from the first frame its alias resolves, in the lane of notes
/// over the rows, and keeps it in its sub-lane while it is pending after a setting changes: the
/// alias's own label, at the same height. Its bracket is solid while current and dashed while
/// pending. SWD's dialog says where it stands.
#[test]
fn a_cited_note_keeps_its_sub_lane_while_pending_and_draws_its_bracket_dashed() {
    use egui_kittest::kittest::Queryable;
    let swd = fixture("identify-swd.tickwave");
    let with = decoded(&swd, TABLES, SPACING);
    let cited = cited(&swd);
    let hand = sidecar(&swd, TABLES, &aliases(&cited[..1]));
    let window = 388 * MS..390 * MS;
    let bytes: Arc<dyn escapement_tickwave_view::Bytes> = Arc::new(Arc::<[u8]>::from(&with[..]));
    let mut h = view_with(
        bytes,
        Some(hand),
        TABLES,
        &["SWCLK", "SWDIO"],
        window,
        1400.0,
    );
    let current = |v: &View| {
        let g = v.decode.lock();
        matches!(&g.phase, Phase::Running(r) if matches!(r.cites[0].state, Cited::Current { .. }))
    };
    stepped(&mut h, "the cited item current", current);
    let label = |h: &Harness<'_, View>| -> Option<(String, f32)> {
        (h.output().shapes.iter()).find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("an SWD transfer") => {
                Some((t.galley.text().to_owned(), t.pos.y))
            }
            _ => None,
        })
    };
    // The note's bracket, in the lane of notes with its label: drawn whole, in how many pieces,
    // and in what ink.
    let mark = |h: &Harness<'_, View>| -> (usize, usize, Vec<egui::Color32>) {
        let clip = (h.output().shapes.iter())
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with("an SWD transfer") => {
                    Some(s.clip_rect)
                }
                _ => None,
            })
            .expect("its label");
        let (mut whole, mut pieces, mut inks) = (0, 0, Vec::new());
        for s in (h.output().shapes.iter()).filter(|s| s.clip_rect == clip) {
            let solid = |c: &egui::epaint::ColorMode| match c {
                egui::epaint::ColorMode::Solid(c) => *c,
                _ => egui::Color32::TRANSPARENT,
            };
            match &s.shape {
                egui::Shape::Path(p) if p.points.len() == 4 => {
                    whole += 1;
                    inks.push(solid(&p.stroke.color));
                }
                egui::Shape::Path(p) => {
                    pieces += 1;
                    inks.push(solid(&p.stroke.color));
                }
                egui::Shape::LineSegment { stroke, .. } => {
                    pieces += 1;
                    inks.push(stroke.color);
                }
                _ => {}
            }
        }
        (whole, pieces, inks)
    };
    let p = super::palette();
    let (text, y) = label(&h).expect("its label drawn");
    let (whole, pieces, inks) = mark(&h);
    assert!(
        whole == 1 && pieces == 0,
        "current: {whole} whole, {pieces} pieces"
    );
    assert_eq!(inks, [p.ink_2], "current in ink-2");
    assert!(text.starts_with("an SWD transfer: "), "{text}");
    // The rows under the lane of notes.
    let lane = (h.output().shapes.iter()).find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text() == "SWCLK" && t.pos.x < 500.0 => Some(t.pos.y),
        _ => None,
    });
    assert!(
        lane.is_some_and(|l| l > y),
        "the first lane at {lane:?}, the label at {y}"
    );
    // SWD's dialog says where the transfer it cites stands.
    super::open_form(&mut h, "SWD");
    assert!(
        h.query_by_label_contains("current, from the decode record")
            .is_some()
    );
    super::set_in_form(&mut h, "SWD", &[("Turnaround cycles", "2")]);
    let pending = {
        let g = h.state().decode.lock();
        matches!(&g.phase, Phase::Running(r) if matches!(r.cites[0].state, Cited::Pending(_)))
    };
    assert!(pending, "pending after the change");
    let (text, at) = label(&h).expect("its label drawn while pending");
    let (whole, pieces, inks) = mark(&h);
    assert!(
        whole == 0 && pieces >= 2,
        "pending: {whole} whole, {pieces} pieces"
    );
    let pale = p.ink_2.gamma_multiply(p.pale);
    assert!(inks.iter().all(|&c| c == pale), "pending pale: {inks:?}");
    assert_eq!(
        (text.as_str(), at),
        ("an SWD transfer", y),
        "its own label, in its sub-lane"
    );
    // SWD's dialog again: the transfer stands on the pass with these settings now, pending or,
    // where the pass has passed it as the dialog opened, current.
    super::open_form(&mut h, "SWD");
    assert!(
        h.query_by_label_contains("the pass with these settings")
            .is_some()
    );
    assert!(
        h.query_by_label_contains("from the decode record")
            .is_none()
    );
}

/// Each alias's state in `v`'s decode, once it runs.
pub(super) fn of_view(v: &View) -> Option<Vec<Cited>> {
    let g = v.decode.lock();
    match &g.phase {
        Phase::Running(r) => Some(states(r)),
        _ => None,
    }
}

/// How many of `states` are current from the record, current from the pass, pending and missing.
pub(super) fn counted(states: &[Cited]) -> String {
    let n = |f: fn(&Cited) -> bool| states.iter().filter(|s| f(s)).count();
    format!(
        "{} current from the record, {} current from the pass, {} pending, {} missing",
        n(|s| matches!(s, Cited::Current { record: true, .. })),
        n(|s| matches!(s, Cited::Current { record: false, .. })),
        n(|s| matches!(s, Cited::Pending(_))),
        n(|s| matches!(s, Cited::Missing(_))),
    )
}

/// Sets the peak resident set to the resident set now, so the next read is this phase's peak;
/// the resident set it starts from.
fn reset_peak_rss() -> String {
    let _ = std::fs::write("/proc/self/clear_refs", "5");
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    (status.lines())
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .map_or_else(|| "unknown".into(), |v| v.trim().to_owned())
}

/// From opening the recording `TICKWAVE_RECORD_REC` names, with its decode record, read with the
/// hand-written file `TICKWAVE_CITE_SIDECAR` names and decoded with the recipe
/// `TICKWAVE_DECODE_RECIPE` names, to the first frame with every alias current, at a window of
/// 400 µs about the first alias's anchor. Then, the settings of the recipe
/// `TICKWAVE_CHANGED_RECIPE` names given to the first analysis whose settings it changes, to the
/// first frame with none pending; then, set back, to every one current from the record again.
/// Frames paced at 60 Hz; the resident set read at the start of each phase and its peak at the
/// end.
///
///     TICKWAVE_RECORD_REC=DECODED TICKWAVE_CITE_SIDECAR=SIDECAR TICKWAVE_DECODE_RECIPE=RECIPE \
///         TICKWAVE_CHANGED_RECIPE=CHANGED taskset -c 0 cargo test --release \
///         -p escapement-tickwave-egui --features decode --lib tests::cite::cited_to_current \
///         -- --ignored --nocapture
#[test]
#[ignore = "prints wall-clock latencies and the peak resident set"]
fn cited_to_current() {
    use escapement_tickwave_view::format::annotations::Citation;
    let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n} unset"));
    let bytes: Arc<dyn escapement_tickwave_view::Bytes> =
        Arc::new(std::fs::File::open(var("TICKWAVE_RECORD_REC")).unwrap());
    let hand = std::fs::read_to_string(var("TICKWAVE_CITE_SIDECAR")).unwrap();
    let text = std::fs::read_to_string(var("TICKWAVE_DECODE_RECIPE")).unwrap();
    let changed_text = std::fs::read_to_string(var("TICKWAVE_CHANGED_RECIPE")).unwrap();
    let (recipe, changed) = (
        Recipe::parse(&text).unwrap(),
        Recipe::parse(&changed_text).unwrap(),
    );
    let k_recipe = (recipe.analyses.iter().zip(&changed.analyses))
        .position(|(a, b)| a.settings != b.settings)
        .expect("a setting changed");
    let rec = escapement_tickwave_view::Recording::open(
        Arc::clone(&bytes),
        escapement_tickwave_view::Cache::new(64 << 20),
    )
    .unwrap();
    let rec = rec.with_sidecar(&hand, &[]).unwrap();
    let aliases = rec.decoded_aliases().unwrap();
    let first = Citation::parse(&aliases[0].1.citation).unwrap().anchor;
    let per_us = rec.timebase().num() as f64 / rec.timebase().den() as f64 / 1e6;
    let half = (200.0 * per_us) as i64;
    let channels: Vec<String> = (recipe.analyses[0].inputs.iter())
        .filter_map(|(_, i)| match i {
            escapement_tickwave_decode::recipe::Input::Channel(c) => Some(c.clone()),
            escapement_tickwave_decode::recipe::Input::Analysis(_) => None,
        })
        .filter(|c| rec.channel(c).is_some())
        .collect();
    let channels: Vec<&str> = channels.iter().map(String::as_str).collect();
    drop(rec);
    cpu_cap();
    println!("{} aliases, the first at {first}", aliases.len());
    let run =
        |h: &mut Harness<'_, View>, what: &str, from: String, done: &dyn Fn(&[Cited]) -> bool| {
            let start = Instant::now();
            let mut next = Instant::now();
            let states = loop {
                h.step();
                if let Some(s) = of_view(h.state())
                    && done(&s)
                {
                    break s;
                }
                assert!(start.elapsed() < Duration::from_secs(1800), "{what}");
                pace(&mut next);
            };
            println!(
                "{what}: {:.2} ms; {}; resident from {from}, peak {}",
                start.elapsed().as_secs_f64() * 1e3,
                counted(&states),
                peak_rss()
            );
        };
    let all_current = |s: &[Cited]| s.iter().all(|s| matches!(s, Cited::Current { .. }));
    let from_record =
        |s: &[Cited]| (s.iter()).all(|s| matches!(s, Cited::Current { record: true, .. }));
    let none_pending = |s: &[Cited]| !s.iter().any(|s| matches!(s, Cited::Pending(_)));
    let from = reset_peak_rss();
    let mut h = view_with(
        bytes,
        Some(hand),
        &text,
        &channels,
        first - half..first + half,
        1920.0,
    );
    run(
        &mut h,
        "open to every cited item current",
        from,
        &all_current,
    );
    let set = |h: &mut Harness<'_, View>, to: &Recipe| {
        {
            let mut g = h.state().decode.lock();
            let Phase::Running(r) = &mut g.phase else {
                panic!("running")
            };
            let id = &to.analyses[k_recipe].id;
            let k = (r.lanes.iter())
                .position(|l| r.host.name(l.id) == id)
                .unwrap();
            r.rebind(k, &to.analyses[k_recipe].settings).unwrap();
            let root = r.lanes[k].root;
            r.reread(to, &[root]);
        }
        h.state().decode.wake();
    };
    let from = reset_peak_rss();
    set(&mut h, &changed);
    run(
        &mut h,
        "a setting changed, to none pending",
        from,
        &none_pending,
    );
    let from = reset_peak_rss();
    set(&mut h, &recipe);
    let what = "set back, to every one current from the record";
    run(&mut h, what, from, &from_record);
}
