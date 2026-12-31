//! The decode's worker against the calls that stop it and take its place, and against a read that
//! waits or fails.

use super::super::{Gate, Gated, Opens};
use super::reads::{Noted, paged};
use super::*;
use crate::decode::{Chain, Listing};
use crate::viewer::RETRY;
use escapement_tickwave_decode::citation;
use escapement_tickwave_decoders::swd::TURNAROUND;
use escapement_tickwave_present::decoding::{Hit, SearchFor};
use escapement_tickwave_present::find::{Match, Query};
use escapement_tickwave_view::Bytes;
use std::sync::{Mutex, mpsc};

/// How long a call may take that waits for nothing the test holds back.
const AT_ONCE: Duration = Duration::from_secs(20);

/// A decode of `SWD` over the fixture, every read of it through `gate`, no block kept.
fn started(ctx: &egui::Context, gate: &Arc<Gate>) -> Arc<Decode> {
    started_noting(ctx, gate, Arc::default())
}

/// `started`, the number of each recording it opens put in `opened`.
fn started_noting(
    ctx: &egui::Context,
    gate: &Arc<Gate>,
    opened: Arc<Mutex<Vec<u64>>>,
) -> Arc<Decode> {
    let bytes = Arc::new(std::fs::read(fixture()).unwrap());
    started_over(ctx, bytes, SWD, gate, opened)
}

/// A decode of `recipe` over the recording `bytes` holds, as `started_noting`'s.
fn started_over(
    ctx: &egui::Context,
    bytes: Arc<dyn Bytes>,
    recipe: &str,
    gate: &Arc<Gate>,
    opened: Arc<Mutex<Vec<u64>>>,
) -> Arc<Decode> {
    let gate = Arc::clone(gate);
    let open = move || {
        let gated: Arc<dyn Bytes> = Arc::new(Gated {
            bytes: Arc::clone(&bytes),
            gate: Arc::clone(&gate),
        });
        let recording = Recording::open(gated, Cache::new(0))?;
        opened.lock().unwrap().push(recording.identity());
        Ok(Arc::new(recording))
    };
    let recipe = Recipe::parse(recipe).unwrap();
    let options = DecodeOptions::default();
    Arc::new(Decode::start(ctx, options, registry(), recipe, open))
}

/// `call` on a thread of its own: gives what it returns.
fn apart<T: Send + 'static>(call: impl FnOnce() -> T + Send + 'static) -> mpsc::Receiver<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || tx.send(call()));
    rx
}

/// How many reads a decode of `SWD` makes from opening to the pass's end.
fn reads_of_a_pass() -> u64 {
    const MANY: u64 = 1 << 40;
    let gate: Arc<Gate> = Arc::default();
    gate.pass(MANY);
    let d = started(&egui::Context::default(), &gate);
    until("the pass finishes", || finished(&d));
    MANY - gate.left().unwrap()
}

/// A decode halfway through its pass, a read of it held at `gate`.
fn held_halfway(ctx: &egui::Context, gate: &Arc<Gate>) -> Arc<Decode> {
    gate.pass(reads_of_a_pass() / 2);
    let d = started(ctx, gate);
    until("a read waits", || gate.holding() > 0);
    d
}

/// Let go of on one thread and started again on another, the release returns once the worker it
/// stopped has ended, and the restart's goes on.
#[test]
fn a_release_returns_though_a_restart_follows_before_it_has() {
    let ctx = egui::Context::default();
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    gate.close();
    let d = started(&ctx, &gate);
    until("the bind waits", || gate.holding() > 0);
    let releasing = Arc::clone(&d);
    let released = apart(move || releasing.release());
    until("the release waits for its worker", || d.workers() == 0);
    d.restart(&mut DecodeState::default());
    assert!(released.try_recv().is_err(), "the worker has the file open");
    gate.open();
    released.recv_timeout(AT_ONCE).expect("the release returns");
    until("the restart's pass finishes", || finished(&d));
}

/// A change the reader makes while the host's `reopen` binds on another thread is what the worker
/// decodes with.
#[test]
fn a_setting_changed_while_a_reopen_binds_is_decoded_with() {
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let mut h = configuring(SWD, 0..1_000_000);
    let ctx = h.ctx.clone();
    h.state_mut().decode = started(&ctx, &gate);
    stepped(&mut h, "the pass finishes", finished);
    gate.close();
    let d = Arc::clone(&h.state().decode);
    let reopened = apart(move || d.reopen().map_err(|why| why.to_string()));
    until("the bind waits", || gate.holding() > 0);
    let turnaround = vec![("turnaround".to_owned(), Setting::Int(2))];
    h.state_mut().decoded.decoders.change = Some(crate::decode::Change::Settings(0, turnaround));
    h.run_steps(2);
    let asked = h.state().decode.recipe();
    assert_eq!(asked.analyses[0].settings.len(), 1, "the recipe has it");
    gate.open();
    assert_eq!(reopened.recv_timeout(AT_ONCE), Ok(Ok(())));
    stepped(&mut h, "the pass finishes again", finished);
    let d = &h.state().decode;
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    let bound = r.host.settings(r.lanes[0].id);
    assert_eq!(bound.int(TURNAROUND), Ok(2));
}

/// A decoder taken off comes back when the host takes that back while the rest still binds.
#[test]
fn analyses_given_back_while_a_change_binds_are_decoded() {
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let d = started(&egui::Context::default(), &gate);
    until("the pass finishes", || finished(&d));
    let had = d.recipe();
    let mut state = DecodeState::default();
    gate.close();
    d.take_off(&mut state, "swd");
    until("the bind without it waits", || gate.holding() > 0);
    d.take_recipe(&mut state, &had);
    gate.open();
    until("what is asked for is bound", || !d.lock().rebinding);
    until("the pass finishes again", || finished(&d));
    assert_eq!(d.recipe(), had);
    with(&d, |r| assert_eq!(r.lanes.len(), had.analyses.len()));
}

/// A restart that comes while a `reopen` binds is the one decoded: its opener may give another
/// recording than the `reopen`'s did.
#[test]
fn a_restart_while_a_reopen_binds_is_the_one_decoded() {
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let opened: Arc<Mutex<Vec<u64>>> = Arc::default();
    let d = started_noting(&egui::Context::default(), &gate, Arc::clone(&opened));
    until("the pass finishes", || finished(&d));
    gate.close();
    let again = Arc::clone(&d);
    let reopened = apart(move || again.reopen().is_ok());
    until("the reopen's bind waits", || gate.holding() == 1);
    // The reads are let through one at a time, so the reopen's recording is open first.
    while opened.lock().unwrap().len() < 2 {
        gate.pass(1);
        std::thread::yield_now();
    }
    gate.close();
    d.restart(&mut DecodeState::default());
    gate.open();
    assert_eq!(reopened.recv_timeout(AT_ONCE), Ok(true));
    until("the pass finishes again", || finished(&d));
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    let opened = opened.lock().unwrap();
    assert_eq!(opened.len(), 3);
    assert_eq!(r.recording.identity(), opened[2]);
}

/// A decode dropped while its worker waits for a read goes at once: the worker ends by itself once
/// the read returns.
#[test]
fn a_dropped_decode_waits_for_no_read() {
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let d = held_halfway(&egui::Context::default(), &gate);
    let dropped = apart(move || drop(d));
    dropped.recv_timeout(AT_ONCE).expect("the drop returns");
    assert_eq!(gate.holding(), 1, "the read is still out");
}

/// Nor does a restart wait for the bind it replaces, whose recording is never shown.
#[test]
fn a_restart_waits_for_no_bind() {
    let ctx = egui::Context::default();
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    gate.close();
    let d = started(&ctx, &gate);
    until("the bind waits", || gate.holding() > 0);
    let again = Arc::clone(&d);
    let restarted = apart(move || again.restart(&mut DecodeState::default()));
    restarted
        .recv_timeout(AT_ONCE)
        .expect("the restart returns");
    gate.open();
    until("the pass finishes", || finished(&d));
}

/// How many items each analysis's pass has counted.
fn counted(d: &Decode) -> Vec<u64> {
    let g = d.lock();
    let Phase::Running(r) = &g.phase else {
        panic!("running");
    };
    (r.lanes.iter())
        .map(|l| l.tally.count(0, i64::MAX, 0.0).0)
        .collect()
}

/// A read of the pass that fails is said, and made again after the plot's wait: once it reads, the
/// failure goes and the pass ends with what an unbroken one counts. The analyses stay as they were
/// meanwhile, their tracks with them.
#[test]
fn a_read_of_the_pass_that_fails_is_made_again_after_the_plots_wait() {
    let ctx = egui::Context::default();
    let whole = decoding(&ctx, SWD);
    until("an unbroken pass finishes", || finished(&whole));
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let d = held_halfway(&ctx, &gate);
    gate.fail(true);
    gate.open();
    until("the failure is said", || d.failure().is_some());
    let first = Instant::now();
    let said = d.failure().unwrap();
    assert!(said.contains("unreadable"), "{said}");
    assert_eq!(d.progress(), Progress::Refused(said));
    assert!(matches!(d.lock().phase, Phase::Running(_)), "still there");
    assert_eq!(gate.failed(), 1);
    until("the read is made again", || gate.failed() > 1);
    // The first failed a moment before it was seen to have.
    assert!(first.elapsed().as_secs_f64() > RETRY - 0.5);
    assert!(d.failure().is_some(), "said until a read succeeds");
    gate.fail(false);
    until("the pass finishes", || finished(&d));
    assert_eq!(d.failure(), None);
    assert_eq!(counted(&d), counted(&whole));
}

/// A window whose reads fail is decoded once they read again, with nothing asking for it anew.
#[test]
fn a_window_whose_reads_failed_is_decoded_once_they_read() {
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let d = started(&egui::Context::default(), &gate);
    until("the pass finishes", || finished(&d));
    gate.fail(true);
    let window = 377_000_000..377_400_000;
    d.show(window.clone(), 1_000.0, 1e9);
    until("the failure is said", || d.failure().is_some());
    gate.fail(false);
    until("the window is decoded", || {
        let g = d.lock();
        matches!(&g.phase, Phase::Running(r) if r.chains[0].drawn.is_some())
    });
    assert_eq!(d.failure(), None);
    assert_eq!(d.shown(), Some(window));
}

/// A recording whose opening fails to read is opened again after the same wait.
#[test]
fn a_bind_whose_read_failed_is_made_again() {
    let ctx = egui::Context::default();
    let gate: Arc<Gate> = Arc::default();
    gate.fail(true);
    let d = started(&ctx, &gate);
    until("the failure is said", || d.failure().is_some());
    gate.fail(false);
    until("the pass finishes", || finished(&d));
    assert_eq!(d.failure(), None);
}

/// So is one that a `reopen` made, whose caller has the failure.
#[test]
fn a_reopen_whose_read_failed_is_made_again() {
    let gate: Arc<Gate> = Arc::default();
    let d = started(&egui::Context::default(), &gate);
    until("the pass finishes", || finished(&d));
    gate.fail(true);
    let why = d.reopen().unwrap_err().to_string();
    assert_eq!(d.progress(), Progress::Refused(why));
    gate.fail(false);
    until("the pass finishes again", || finished(&d));
    assert_eq!(d.failure(), None);
}

/// A file replaced under the reader is not read again by itself, as the plot leaves it. Another
/// window has what failed read again, the pass's read too.
#[test]
fn a_file_replaced_is_read_again_only_for_another_window() {
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let d = held_halfway(&egui::Context::default(), &gate);
    gate.fail(true);
    gate.replaced(true);
    gate.open();
    until("the failure is said", || d.failure().is_some());
    let first = Instant::now();
    until("the plot's wait has passed", || {
        first.elapsed().as_secs_f64() > 1.25 * RETRY
    });
    assert_eq!(gate.failed(), 1);
    // Too crowded to decode for itself, so all there is to read is the pass's.
    let length = with(&d, |r| r.recording.length());
    d.show(0..length, 10.0, 1e9);
    until("the pass's read is made again", || gate.failed() > 1);
}

/// Holds that a frame gets the analyses at once.
fn free(d: &Arc<Decode>) {
    let d = Arc::clone(d);
    let locked = apart(move || drop(d.lock()));
    locked
        .recv_timeout(AT_ONCE)
        .expect("a frame waits for no read");
}

/// Lets `d`'s reads through `gate`, closed, one at a time until `done`, and holds that a frame gets
/// the analyses during each. How many there were.
fn free_through(d: &Arc<Decode>, gate: &Gate, done: impl Fn(&Running) -> bool) -> u64 {
    let since = Instant::now();
    let mut reads = 0;
    loop {
        assert!(since.elapsed() < Duration::from_secs(120), "it never ends");
        let held = gate.holding() > 0;
        free(d);
        if with(d, |r| done(r)) {
            return reads;
        }
        if held {
            gate.pass(1);
            until("the read goes on", || gate.left() == Some(0));
            reads += 1;
        }
        std::thread::yield_now();
    }
}

/// `of` the analyses running.
fn with<T>(d: &Decode, of: impl FnOnce(&mut Running) -> T) -> T {
    match &mut d.lock().phase {
        Phase::Running(r) => of(r),
        _ => panic!("running"),
    }
}

/// Whether lane 0's chain drawn covers `window`.
fn draws(r: &Running, window: &Range<i64>) -> bool {
    let covers = |c: &Chain| c.axis.start <= window.start && window.end <= c.axis.end;
    r.chains[0].pending.is_none() && r.chains[0].drawn.as_ref().is_some_and(covers)
}

/// While a read of the pass is out, a frame has the analyses to draw.
#[test]
fn a_frame_waits_for_no_read_of_the_pass() {
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let d = held_halfway(&egui::Context::default(), &gate);
    free(&d);
}

/// A decode of `SWD` over `paged`, which holds its record: no pass runs, and what it decodes it
/// reads for. The transfers' starts.
fn recorded(gate: &Arc<Gate>, file: Arc<Noted>) -> (Arc<Decode>, Vec<i64>) {
    let all = super::super::record::kept(file.bytes(), SWD);
    let transfers = (all.store(all.index("swd").unwrap()).items().values())
        .filter(|i| i.id.kind == escapement_tickwave_decoders::swd::TRANSFER)
        .map(|i| i.start)
        .collect();
    let d = started_over(&egui::Context::default(), file, SWD, gate, Arc::default());
    until("every chain from the record", || finished(&d));
    (d, transfers)
}

/// Nor for those of a window, the List's span, a find or a cited item, which derive from the
/// decode record's checkpoints.
#[test]
fn a_frame_waits_for_no_read_of_what_it_asked_for() {
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let (d, at) = recorded(&gate, Noted::new(paged()));
    let window = at[1_000]..at[1_004];
    gate.close();
    d.show(window.clone(), 1_400.0, 1e9);
    let window_reads = free_through(&d, &gate, |r| draws(r, &window));
    let list = at[200]..at[230];
    with(&d, |r| r.list_span(0, list).map(drop)).unwrap();
    d.wake();
    let list_reads = free_through(&d, &gate, |r| r.listed() == Some(Listing::Listed));
    let query = Query::parse("read").unwrap();
    with(&d, |r| {
        r.find_matches(query, Some(0), at[300]..at[400], vec![])
    });
    d.wake();
    let find_reads = free_through(&d, &gate, |r| r.search(SearchFor::Find).unwrap().over());
    let anchor = with(&d, |r| {
        let first = r.search(SearchFor::Find).unwrap().rows(None).next();
        let Some(Hit::Item(_, Match { id: cited, .. })) = first else {
            panic!("nothing found")
        };
        let cited = citation("swd", &r.lanes[0].schema, cited);
        r.request_citation(&cited).unwrap();
        cited
    });
    d.wake();
    let cited = |r: &Running| r.citation_target(&anchor).unwrap().is_some();
    let cite_reads = free_through(&d, &gate, cited);
    for n in [window_reads, list_reads, find_reads, cite_reads] {
        // The checkpoint's frame, and a block of each channel at least.
        assert!(
            n >= 3,
            "{window_reads} {list_reads} {find_reads} {cite_reads}"
        );
    }
}

/// A change the reader makes while a read is out decodes as a decode with it from the start: what
/// the read gave is of the chain as it was.
#[test]
fn a_setting_changed_while_a_read_is_out_takes_nothing_from_it() {
    let turnaround = vec![("turnaround".to_owned(), Setting::Int(2))];
    let ctx = egui::Context::default();
    let whole = decoding(&ctx, SWD);
    until("a decode without it finishes", || finished(&whole));
    with(&whole, |r| r.rebind(0, &turnaround)).unwrap();
    whole.wake();
    until("a decode with it finishes", || finished(&whole));
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let d = held_halfway(&ctx, &gate);
    with(&d, |r| r.rebind(0, &turnaround)).unwrap();
    gate.open();
    until("the pass finishes", || finished(&d));
    assert_eq!(counted(&d), counted(&whole));
}

/// A window left while a read for it is out gives way to the one shown.
#[test]
fn a_window_left_while_its_read_is_out_gives_way_to_the_next() {
    let gate: Arc<Gate> = Arc::default();
    let _opens = Opens(Arc::clone(&gate));
    let (d, at) = recorded(&gate, Noted::new(paged()));
    for reads in 0..6 {
        gate.pass(reads);
        let (left, next) = (at[1_000]..at[1_004], at[500]..at[504]);
        d.show(left, 1_400.0, 1e9);
        until("a read of it is out", || gate.holding() > 0);
        gate.open();
        until("the next is decoded", || {
            // As a view does each frame.
            d.show(next.clone(), 1_400.0, 1e9);
            d.shown().as_ref() == Some(&next) && with(&d, |r| draws(r, &next))
        });
        let starts = with(&d, |r| {
            let items = r.source(0, &next).items;
            (at[500..504].iter())
                .filter(|&&t| items.values().any(|i| i.start == t))
                .count()
        });
        assert_eq!(starts, 4, "after {reads} reads");
    }
}

/// A frame of the decode record that fails to read is read again after the plot's wait, and the
/// window derives from its checkpoint: the record stays in use, with no pass in its place.
#[test]
fn a_checkpoint_that_fails_to_read_is_read_again_and_the_record_stays() {
    let gate: Arc<Gate> = Arc::default();
    let file = Noted::new(paged());
    let place = super::super::record::placed(file.bytes()).0;
    let (d, at) = recorded(&gate, Arc::clone(&file));
    let said = with(&d, |r| r.recorded(0));
    // The recording ends with its footer: the frames lie before it.
    (file.fails.lock().unwrap()).push(place.offset..place.offset + place.length);
    let window = at[1_000]..at[1_004];
    d.show(window.clone(), 1_400.0, 1e9);
    until("the failure is said", || d.failure().is_some());
    let first = Instant::now();
    assert!(!with(&d, |r| draws(r, &window)));
    assert_eq!(with(&d, |r| r.recorded(0)), said);
    file.fails.lock().unwrap().clear();
    until("the window is decoded", || with(&d, |r| draws(r, &window)));
    assert!(first.elapsed().as_secs_f64() > RETRY - 0.5);
    assert_eq!(d.failure(), None);
    with(&d, |r| {
        assert_eq!(r.recorded(0), said);
        let swd = r.lanes[0].id;
        assert!(r.host.held(swd), "no pass took the record's place");
        assert!(!r.chains[0].drawn.as_ref().unwrap().provisional);
    });
}

/// The pass of a chain the record doesn't give runs on while a frame of it fails to read.
#[test]
fn a_pass_goes_on_while_a_checkpoint_fails_to_read() {
    let gate: Arc<Gate> = Arc::default();
    let file = Noted::new(paged());
    let place = super::super::record::placed(file.bytes()).0;
    let (d, at) = recorded(&gate, Arc::clone(&file));
    (file.fails.lock().unwrap()).push(place.offset..place.offset + place.length);
    d.show(at[1_000]..at[1_004], 1_400.0, 1e9);
    until("the failure is said", || d.failure().is_some());
    let mut recipe = d.recipe();
    let mut alone = recipe.clone();
    alone.analyses.truncate(1);
    alone.analyses[0].id = "again".to_owned();
    with(&d, |r| {
        let mut refused = None;
        let change = crate::decode::Change::Add(alone);
        r.apply(change, &mut recipe, &mut refused, &registry());
        assert_eq!(refused, None);
    });
    d.wake();
    until("its pass finishes", || {
        with(&d, |r| r.host.over(r.lanes[2].id))
    });
    assert!(d.failure().is_some(), "the frame still fails");
}

/// A decoder on each line of `paged`.
const EACH: &str = r#"
[[decode]]
id = "clock"
decoder = "uart"
version = 1
inputs = { line = "SWCLK" }
settings = { baud = 4000000 }

[[decode]]
id = "data"
decoder = "uart"
version = 1
inputs = { line = "SWDIO" }
settings = { baud = 4000000 }
"#;

/// Where the blocks of channel `name` lie in `file`, but for those opening it reads.
fn blocks(file: &[u8], name: &str) -> Vec<Range<u64>> {
    let bytes: Arc<dyn Bytes> = Arc::new(file.to_vec());
    let rec = Recording::open(bytes, Cache::new(0)).unwrap();
    let mut out = vec![];
    rec.visit_frames(rec.channel(name).unwrap(), 0..rec.length(), |f| {
        out.push(f.row.offset..f.row.offset + u64::from(f.row.length));
        std::ops::ControlFlow::Continue(())
    })
    .unwrap();
    out.retain(|b| b.end + (32 << 10) < file.len() as u64);
    assert!(out.len() > 10, "{name}: {}", out.len());
    out
}

/// A channel that doesn't read leaves the other's decoder its window and its whole pass, whichever
/// of them comes first. Meanwhile it's tried again no sooner than after the plot's wait, and once
/// it reads its decoder has all of it too.
#[test]
fn a_channel_that_doesnt_read_stops_no_other_channels_decoder() {
    let ctx = egui::Context::default();
    let gate: Arc<Gate> = Arc::default();
    let start =
        |file: &Arc<Noted>| started_over(&ctx, Arc::clone(file) as _, EACH, &gate, Arc::default());
    let whole = {
        let d = start(&Noted::new(paged()));
        until("an unbroken pass finishes", || finished(&d));
        counted(&d)
    };
    for (broken, name) in [(0, "SWCLK"), (1, "SWDIO")] {
        let file = Noted::new(paged());
        *file.fails.lock().unwrap() = blocks(file.bytes(), name);
        let since = Instant::now();
        let d = start(&file);
        let other = 1 - broken;
        until("bound", || matches!(d.lock().phase, Phase::Running(_)));
        let window = with(&d, |r| r.recording.length() / 2);
        let window = window..window + 20_000;
        until("the other channel is decoded", || {
            d.show(window.clone(), 1_400.0, 1e9);
            with(&d, |r| {
                let drawn = r.chains[other].drawn.as_ref();
                r.host.over(r.lanes[other].id) && drawn.is_some_and(|c| !c.provisional)
            })
        });
        assert_eq!(counted(&d)[other], whole[other]);
        assert!(!with(&d, |r| r.host.over(r.lanes[broken].id)));
        let lane = with(&d, |r| r.lanes[broken].name.clone());
        let says = format!("{lane}'s input doesn't read: unreadable");
        assert_eq!(d.failure(), Some(says), "{name} still fails");
        // Its window's read, and its pass's, which the window's coming has made once more.
        let waits = since.elapsed().as_secs_f64() / RETRY;
        let failed = file.failed();
        assert!(failed as f64 <= 2.0 * waits + 3.0, "{failed} in {waits}");
        file.fails.lock().unwrap().clear();
        until("the pass finishes", || finished(&d));
        assert_eq!((d.failure(), counted(&d)), (None, whole.clone()));
    }
}
