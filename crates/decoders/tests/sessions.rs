//! SWD's sessions on synthetic wires: their counts and clocks, groups, stretches and errors, and
//! the links and labels that join them.

mod common;

use common::*;
use escapement_tickwave_decode::{
    AnalysisId, BindError, Host, Id, InputSpec, Item, KindId, Ref, Setting, Span, Status, Tick,
    Time, name,
};
use escapement_tickwave_decoders::{sessions, swd};

fn all() -> Vec<Span> {
    vec![Span {
        start: Tick::MIN,
        end: Tick::MAX,
    }]
}

/// SWCLK rising at `rises[k]` for bit k and falling 2 ticks later; SWDIO taking bit k 3 ticks
/// after the rise before it.
fn wire(bits: &[bool], rises: &[Tick]) -> Wires {
    let (mut clock, mut data) = (Line::default(), Line::default());
    let mut level = false;
    for (k, &b) in bits.iter().enumerate() {
        if b != level {
            data.edges.push(if k == 0 {
                rises[0] - 5
            } else {
                rises[k - 1] + 3
            });
            level = b;
        }
        clock.edges.extend([rises[k], rises[k] + 2]);
    }
    Wires {
        lines: vec![clock, data],
        end: rises.last().map_or(0, |r| r + 100),
        reversed: false,
    }
}

/// Transfers, each at its own clock period: rises from tick 100, the period after rise `k` of
/// transfer `t` (from its start bit's) `tweak(t, k)` where that says, and the period into
/// transfer `t`'s start bit `into(t)` where that says. With each transfer's first rise.
fn transfers(
    ts: &[(T, Tick)],
    tweak: impl Fn(usize, usize) -> Option<Tick>,
    into: impl Fn(usize) -> Option<Tick>,
) -> (Wires, Vec<Tick>) {
    let plain: Vec<T> = ts.iter().map(|&(t, _)| t).collect();
    let (bits, starts) = bits(&plain);
    let mut rises = vec![100];
    for k in 0..bits.len() - 1 {
        // The idle bits before the first transfer run at its period.
        let period = match starts.iter().rposition(|&s| s <= k) {
            _ if starts.contains(&(k + 1)) => {
                let t = starts.iter().position(|&s| s == k + 1).unwrap_or(0);
                into(t).unwrap_or(ts[t].1)
            }
            Some(t) => tweak(t, k - starts[t]).unwrap_or(ts[t].1),
            None => ts[0].1,
        };
        rises.push(rises[k] + period);
    }
    let firsts = starts.iter().map(|&s| rises[s]).collect();
    (wire(&bits, &rises), firsts)
}

/// SWD and its sessions, bound with `settings`, run to the end.
fn run(w: Wires, settings: &[(&str, Setting)]) -> Result<(Host, [AnalysisId; 2]), BindError> {
    run_reading(w, settings, 64)
}

/// `run`, SWD reading windows of `window` ticks.
fn run_reading(
    w: Wires,
    settings: &[(&str, Setting)],
    window: Tick,
) -> Result<(Host, [AnalysisId; 2]), BindError> {
    let mut h = Host::default();
    let source = InputSpec::Wire {
        source: Box::new(w),
        local: None,
    };
    let s = h.add(
        name("swd"),
        swd::definition(),
        source,
        swd::Swd::factory(window),
        &[],
        all(),
    )?;
    let up = InputSpec::Upstream(s);
    let factory = sessions::Sessions::factory();
    let a = h.add(
        name("sessions"),
        sessions::definition(),
        up,
        factory,
        settings,
        all(),
    )?;
    h.run_until(|_| false).unwrap();
    fits_its_rows(&h, a);
    Ok((h, [s, a]))
}

fn of(h: &Host, a: AnalysisId, kind: KindId) -> Vec<Item> {
    let mut items: Vec<Item> = (h.store(a).items().values())
        .filter(|i| i.id.kind == kind)
        .cloned()
        .collect();
    items.sort_by_key(|i| (i.start, i.id));
    items
}

/// What a view heads `i` with, reading the items it links to once they have closed.
fn heading(h: &Host, a: AnalysisId, i: &Item) -> String {
    let items = h.store(a).items();
    let closed = |id: &Id| items.get(id).filter(|x| x.status.is_some());
    sessions::schema().heading_with(i, &closed)
}

/// Field `f` of `i` as a view writes it.
fn text(i: &Item, f: escapement_tickwave_decode::FieldId) -> String {
    let v = &i
        .field(f)
        .unwrap_or_else(|| panic!("{:?} lacks {f:?}", i.id))
        .value;
    sessions::schema().value_text(i.id.kind, f, v)
}

fn ns(t: u64) -> Setting {
    Setting::Time(Time::ns(t))
}

/// A WAIT to `t`.
fn wait(t: T) -> T {
    T { ack: 2, ..t }
}

#[test]
fn a_session_counts_its_transfers_by_acknowledge_and_its_clocks_are_medians_of_mean_periods() {
    // Reads at 10, 20 and 40 ns, writes at 10 and 20, and a WAIT.
    let ts = [
        (dp_read(0, 1), 10),
        (ap_read(4, 2), 20),
        (wait(dp_read(4, 0)), 10),
        (dp_read(8, 3), 40),
        (dp_write(8, 4), 10),
        (ap_write(0, 5), 20),
    ];
    let (w, _) = transfers(&ts, |_, _| None, |_| None);
    let (h, [swd, a]) = run(w, &[]).unwrap();
    let s = of(&h, a, sessions::SESSION);
    assert_eq!(s.len(), 1);
    assert_eq!(
        heading(&h, a, &s[0]),
        "6 transfers, 5 OK, 1 WAIT; read data 50.0 MHz, write data 66.7 MHz"
    );
    // The request over every OK transfer: 10, 20, 40, 10, 20 ns. The writes' median is the mean
    // of their two, 15 ns.
    let values = [
        (sessions::REQUEST, "50.0 MHz"),
        (sessions::READ_DATA, "50.0 MHz"),
        (sessions::WRITE_DATA, "66.7 MHz"),
        (sessions::TRANSFERS, "6"),
        (sessions::WAITS, "1"),
        (sessions::FAULTS, "0"),
    ];
    for (f, v) in values {
        assert_eq!(text(&s[0], f), v, "{f:?}");
    }
    assert_eq!(
        s[0].id.anchor,
        rise_of(&h, swd, 0),
        "anchored at the first transfer's"
    );
}

/// The anchor of analysis `swd`'s `n`th transfer: the rise that samples its start bit.
fn rise_of(h: &Host, swd: AnalysisId, n: usize) -> Tick {
    let mut t: Vec<Tick> = (h.store(swd).items().keys())
        .filter(|id| id.kind == swd::TRANSFER)
        .map(|id| id.anchor)
        .collect();
    t.sort();
    t[n]
}

#[test]
fn a_pause_longer_than_the_setting_starts_a_session() {
    let ts = [
        (dp_read(0, 1), 10),
        (dp_read(4, 2), 10),
        (dp_read(8, 3), 10),
    ];
    let (w, _) = transfers(&ts, |_, _| None, |t| (t == 2).then_some(50_000));
    let (h, [swd, _]) = run(w.clone(), &[]).unwrap();
    // The pause from where SWD's second transfer ends to where its third starts.
    let mut spans: Vec<(Tick, Tick)> = (h.store(swd).items().values())
        .filter(|i| i.id.kind == swd::TRANSFER)
        .map(|i| (i.start, i.end.unwrap()))
        .collect();
    spans.sort();
    let pause = (spans[2].0 - spans[1].1) as u64;
    assert!(pause > 40_000, "{pause}");
    let sessions = |t: u64| {
        let (h, [_, a]) = run(w.clone(), &[("pause", ns(t))]).unwrap();
        let s = of(&h, a, sessions::SESSION);
        (s.iter())
            .map(|i| (i.id.anchor, text(i, sessions::TRANSFERS)))
            .collect::<Vec<_>>()
    };
    let one = sessions(pause);
    assert_eq!(
        one,
        [(rise_of(&h, swd, 0), "3".to_string())],
        "a pause as long as the setting"
    );
    let two = sessions(pause - 1);
    let want = [
        (rise_of(&h, swd, 0), "2".to_string()),
        (rise_of(&h, swd, 2), "1".to_string()),
    ];
    assert_eq!(two, want, "a pause longer than it");
    let (h, [_, a]) = run(w, &[]).unwrap();
    assert_eq!(of(&h, a, sessions::SESSION).len(), 1, "20 ms by default");
    let (w, _) = transfers(&ts, |_, _| None, |t| (t == 2).then_some(20_000_100));
    let (h, [_, a]) = run_reading(w, &[], 1_000_000).unwrap();
    assert_eq!(of(&h, a, sessions::SESSION).len(), 2);
}

#[test]
fn a_transfer_joins_its_sessions_group_of_its_kind_and_typical_data_period() {
    // Two reads at 10 ns, a write at 10, and a read whose data periods are 16 of 20 ns and 15 of
    // 10: its typical, the median, is 20 ns though its mean is under 16.
    let ts = [
        (dp_read(0, 1), 10),
        (dp_read(4, 2), 10),
        (dp_write(8, 3), 10),
        (dp_read(8, 4), 10),
    ];
    let slow = |t, k| (t == 3 && (13..29).contains(&k)).then_some(20);
    let (w, _) = transfers(&ts, slow, |_| None);
    let (h, [swd, a]) = run(w, &[]).unwrap();
    let groups = of(&h, a, sessions::GROUP);
    let labels: Vec<String> = groups.iter().map(|g| heading(&h, a, g)).collect();
    assert_eq!(
        labels,
        [
            "2 reads whose data periods are mostly 10 ns",
            "1 write whose data periods are mostly 10 ns",
            "1 read whose data periods are mostly 20 ns",
        ]
    );
    let session = of(&h, a, sessions::SESSION)[0].id;
    assert!(groups.iter().all(|g| g.parent == Some(session)));
    let members = of(&h, a, sessions::TRANSFER);
    assert_eq!(members.len(), 4);
    for (n, (m, g)) in members.iter().zip([0, 0, 1, 2]).enumerate() {
        let gid = groups[g].id;
        assert_eq!(m.parent, Some(gid));
        assert_eq!(m.id.anchor, rise_of(&h, swd, n));
        let links: Vec<Ref> = m.links.iter().map(|(_, r)| *r).collect();
        let up = Id::new(swd::TRANSFER, m.id.anchor);
        assert_eq!(links, [Ref::Upstream(up), Ref::Own(gid), Ref::Own(session)]);
        assert!(h.store(swd).items().contains_key(&up));
    }
    assert_eq!(
        heading(&h, a, &members[3]),
        "Read DP 0x08: OK, 0x00000004 (one of 1 whose data periods are mostly 20 ns)"
    );
}

#[test]
fn a_data_period_the_stretch_setting_past_its_groups_typical_is_a_stretch() {
    // Five reads at 10 ns: one with a data period of 13, one of 14, one with three of 14, two of
    // them in a row, and one with the period before its data bit 1 at 30, which is not a data
    // period counted.
    let ts = [
        (dp_read(0, 1), 10),
        (dp_read(0, 2), 10),
        (dp_read(0, 3), 10),
        (dp_read(0, 4), 10),
        (dp_read(0, 5), 10),
    ];
    let tweak = |t, k| match (t, k) {
        (1, 20) => Some(13),
        (2, 30) | (3, 14) | (3, 15) | (3, 43) => Some(14),
        (4, 12) => Some(30),
        _ => None,
    };
    let (w, firsts) = transfers(&ts, tweak, |_| None);
    let stretches = |by: Option<u64>| {
        let given: Vec<(&str, Setting)> = by.map(|n| ("stretch", ns(n))).into_iter().collect();
        let (h, [_, a]) = run(w.clone(), &given).unwrap();
        let g = of(&h, a, sessions::GROUP);
        assert_eq!(g.len(), 1);
        let st = of(&h, a, sessions::STRETCH);
        (h, a, text(&g[0], sessions::STRETCHED), st)
    };
    let (h, a, stretched, st) = stretches(None);
    assert_eq!(stretched, "2", "two transfers, at 4 ns by default");
    let at: Vec<Tick> = st.iter().map(|i| i.id.anchor).collect();
    let late = |t: usize, k: usize| {
        if t == 3 {
            4 * (k.clamp(14, 16) - 14) as Tick
        } else {
            0
        }
    };
    let rise = |t: usize, k: usize| firsts[t] + 10 * k as Tick + late(t, k);
    assert_eq!(at, [rise(2, 30), rise(3, 14), rise(3, 15), rise(3, 43)]);
    assert_eq!(
        heading(&h, a, &st[0]),
        "A read-data period of 14 ns among mostly 10 ns ones; 2 of 5 reads have one"
    );
    let transfer = of(&h, a, sessions::TRANSFER)[2].id;
    assert_eq!(st[0].parent, Some(transfer));
    assert_eq!((st[0].start, st[0].end), (at[0], Some(at[0] + 14 + 1)));
    let (_, _, stretched, st) = stretches(Some(3));
    assert_eq!((stretched.as_str(), st.len()), ("3", 5), "13 ns is 3 past");
    let (_, _, stretched, st) = stretches(Some(5));
    assert_eq!((stretched.as_str(), st.len()), ("0", 0));
}

#[test]
fn a_stretch_in_a_group_of_one_says_it_has_one() {
    let (w, _) = transfers(
        &[(dp_read(0, 1), 10)],
        |_, k| (k == 20).then_some(14),
        |_| None,
    );
    let (h, [_, a]) = run(w, &[]).unwrap();
    let st = of(&h, a, sessions::STRETCH);
    assert_eq!(
        heading(&h, a, &st[0]),
        "A read-data period of 14 ns among mostly 10 ns ones; 1 of 1 read has one"
    );
}

#[test]
fn each_error_is_numbered_among_its_sessions_and_counted_once_the_session_has_closed() {
    let ts = [
        (wait(dp_read(4, 0)), 10),
        (
            T {
                ack: 4,
                ..dp_write(8, 0)
            },
            10,
        ),
        (dp_read(0, 1), 10),
        (wait(ap_read(0xC, 0)), 10),
        (
            T {
                ack: 7,
                ..dp_read(0, 0)
            },
            10,
        ),
        (
            T {
                ack: 3,
                ..dp_read(0, 0)
            },
            10,
        ),
        (wait(dp_read(4, 0)), 10),
    ];
    let into = |t| (t == 6).then_some(5_000);
    let (w, _) = transfers(&ts, |_, _| None, into);
    let (h, [_, a]) = run(w, &[("pause", ns(1000))]).unwrap();
    let s = of(&h, a, sessions::SESSION);
    assert_eq!(s.len(), 2);
    assert_eq!(
        heading(&h, a, &s[0]),
        "6 transfers, 2 WAIT, 1 OK, 1 FAULT, 1 no acknowledge, 1 invalid acknowledge; read data \
         100.0 MHz"
    );
    let label =
        |kind| -> Vec<String> { of(&h, a, kind).iter().map(|i| heading(&h, a, i)).collect() };
    assert_eq!(
        label(sessions::WAIT),
        [
            "WAIT to a read DP 0x04 (1 of 2)",
            "WAIT to a read AP 0x0C (2 of 2)",
            "WAIT to a read DP 0x04 (1 of 1)",
        ]
    );
    assert_eq!(
        label(sessions::FAULT),
        ["FAULT to a write DP 0x08 (1 of 1)"]
    );
    assert_eq!(label(sessions::NO_ACK).len(), 1);
    assert_eq!(label(sessions::BAD_ACK).len(), 1);
    for kind in [
        sessions::WAIT,
        sessions::FAULT,
        sessions::NO_ACK,
        sessions::BAD_ACK,
    ] {
        for e in of(&h, a, kind) {
            let session = s.iter().rev().find(|x| x.start <= e.start).unwrap().id;
            assert_eq!(e.parent, Some(session));
            assert_eq!(e.links[1].1, Ref::Own(session));
            assert!(matches!(e.links[0].1, Ref::Upstream(up) if up.anchor == e.id.anchor));
        }
    }
}

#[test]
fn a_wrong_data_parity_is_an_error_of_its_session() {
    let ts = [(dp_read(0, 1), 10), (dp_write(4, 2), 10)];
    let plain: Vec<T> = ts.iter().map(|&(t, _)| t).collect();
    let (mut bits, starts) = bits(&plain);
    // A read's parity is bit 44 of it, a write's bit 45.
    bits[starts[0] + 44] ^= true;
    bits[starts[1] + 45] ^= true;
    // The read's parity error over two stretches in a row: three at once in the data's row.
    let late = |k: usize| 10 * (k.clamp(starts[0] + 21, starts[0] + 23) - (starts[0] + 21));
    let rises: Vec<Tick> = (0..bits.len())
        .map(|k| 100 + 10 * k as Tick + late(k) as Tick)
        .collect();
    let (h, [_, a]) = run(wire(&bits, &rises), &[]).unwrap();
    assert_eq!(of(&h, a, sessions::STRETCH).len(), 2);
    let labels: Vec<String> = (of(&h, a, sessions::PARITY).iter())
        .map(|i| heading(&h, a, i))
        .collect();
    assert_eq!(
        labels,
        [
            "Read data parity wrong (1 of 2)",
            "Write data parity wrong (2 of 2)"
        ]
    );
    let s = &of(&h, a, sessions::SESSION)[0];
    assert_eq!(text(s, sessions::PARITIES), "2");
}

#[test]
fn a_session_holds_at_most_256_groups() {
    let ts: Vec<(T, Tick)> = (0..257).map(|k| (dp_read(0, k), 10 + k as Tick)).collect();
    let (w, _) = transfers(&ts, |_, _| None, |_| None);
    let (h, [_, a]) = run(w, &[]).unwrap();
    let s = &of(&h, a, sessions::SESSION)[0];
    assert_eq!(text(s, sessions::TRANSFERS), "257");
    assert_eq!(of(&h, a, sessions::GROUP).len(), 256);
    assert_eq!(
        of(&h, a, sessions::TRANSFER).len(),
        256,
        "the last joins none"
    );
}

#[test]
fn its_settings_are_times_its_wires_ticks_convert() {
    /// `Wires` that do not say how long a tick is.
    struct Untimed(Wires);
    impl escapement_tickwave_decode::Source for Untimed {
        fn window(
            &mut self,
            from: Tick,
            upto: Tick,
            most: usize,
            cancel: &std::sync::atomic::AtomicBool,
        ) -> Result<
            Option<escapement_tickwave_decode::Window>,
            escapement_tickwave_decode::SourceError,
        > {
            self.0.window(from, upto, most, cancel)
        }
        fn binding(&self) -> escapement_tickwave_decode::Binding {
            self.0.binding()
        }
        fn ports(&self) -> Vec<bool> {
            self.0.ports()
        }
    }
    let (w, _) = transfers(&[(dp_read(0, 1), 10)], |_, _| None, |_| None);
    let mut h = Host::default();
    let source = InputSpec::Wire {
        source: Box::new(Untimed(w)),
        local: None,
    };
    let s = h.add(
        name("swd"),
        swd::definition(),
        source,
        swd::Swd::factory(64),
        &[],
        all(),
    );
    let up = InputSpec::Upstream(s.unwrap());
    let factory = sessions::Sessions::factory();
    let a = h.add(
        name("sessions"),
        sessions::definition(),
        up,
        factory,
        &[],
        all(),
    );
    assert_eq!(a.err(), Some(BindError::NoTick(name("pause"))));
}

#[test]
fn window_size_does_not_change_its_items() {
    let ts = [
        (dp_read(0, 1), 10),
        (wait(dp_read(4, 0)), 10),
        (dp_write(8, 3), 20),
        (dp_read(8, 4), 10),
    ];
    let tweak = |t, k| (t == 3 && k == 20).then_some(30);
    let (w, _) = transfers(&ts, tweak, |t| (t == 2).then_some(5_000));
    let pause = [("pause", ns(1000))];
    let items = |window: Tick| {
        let mut h = Host::default();
        let source = InputSpec::Wire {
            source: Box::new(w.clone()),
            local: None,
        };
        let s = h.add(
            name("swd"),
            swd::definition(),
            source,
            swd::Swd::factory(window),
            &[],
            all(),
        );
        let up = InputSpec::Upstream(s.unwrap());
        let factory = sessions::Sessions::factory();
        let def = sessions::definition();
        let a = h
            .add(name("sessions"), def, up, factory, &pause, all())
            .unwrap();
        h.run_until(|_| false).unwrap();
        let v: Vec<Item> = h.store(a).items().values().cloned().collect();
        format!("{v:?}")
    };
    let want = items(64);
    for kind in [
        "KindId(0)",
        "KindId(1)",
        "KindId(2)",
        "KindId(3)",
        "KindId(4)",
    ] {
        assert!(want.contains(kind), "{kind}");
    }
    for window in [7, 1000, 100_000_000] {
        assert_eq!(items(window), want, "window {window}");
    }
}

/// SWD and its sessions on `w` with `settings`, SWD reading windows of `window` ticks; each
/// decoder swapped every `every`th turn for one restored from its state where `every` is given.
fn swapped(
    w: Wires,
    settings: &[(&str, Setting)],
    window: Tick,
    every: Option<usize>,
) -> (Host, [AnalysisId; 2], [Written; 2]) {
    use escapement_tickwave_decode::{Factory, Restorer};
    let written: [Written; 2] = Default::default();
    let f = |k: usize, factory: Factory, restorer: Restorer| match every {
        Some(n) => swapping(factory, restorer, n, &written[k]),
        None => factory,
    };
    let mut h = Host::default();
    let s = h
        .add(
            name("swd"),
            swd::definition(),
            InputSpec::Wire {
                source: Box::new(w),
                local: None,
            },
            f(0, swd::Swd::factory(window), swd::Swd::restorer(window)),
            &[],
            all(),
        )
        .unwrap();
    let factory = sessions::Sessions::factory();
    let a = h
        .add(
            name("sessions"),
            sessions::definition(),
            InputSpec::Upstream(s),
            f(1, factory, sessions::Sessions::restorer()),
            settings,
            all(),
        )
        .unwrap();
    h.run_until(|_| false).unwrap();
    (h, [s, a], written)
}

/// Two sessions 30 µs apart, past `pause`, with reads, writes, WAITs and a FAULT at several
/// clocks, and stretches.
fn two_sessions() -> Wires {
    let fault = |t: T| T { ack: 4, ..t };
    let ts = [
        (dp_read(0, 1), 10),
        (ap_read(4, 2), 20),
        (wait(dp_read(4, 0)), 10),
        (dp_read(8, 3), 40),
        (dp_write(8, 4), 10),
        (ap_write(0, 5), 20),
        (dp_read(0, 6), 10),
        (fault(dp_write(4, 0)), 10),
        (dp_read(0, 7), 10),
        (ap_write(0, 8), 20),
    ];
    let stretch = |t: usize, k: usize| (t == 1 && k == 20 || t == 6 && k == 30).then_some(70);
    let (w, _) = transfers(&ts, stretch, |t| (t == 6).then_some(30_000));
    w
}

/// A pause between transfers that `two_sessions` passes once.
fn pause() -> (&'static str, Setting) {
    ("pause", ns(20_000))
}

/// Windows of a few ticks end turns inside every transfer, its parts and errors, and a
/// session's groups and stretches.
#[test]
fn a_state_restored_at_any_turn_decodes_the_rest_as_an_unbroken_run_does() {
    let w = two_sessions();
    for settings in [vec![pause()], vec![pause(), ("stretch", ns(2))]] {
        for (window, every) in [(3, 1), (40, 1), (40, 5), (1 << 20, 1)] {
            let (want, a, _) = swapped(w.clone(), &settings, window, None);
            let (got, _, written) = swapped(w.clone(), &settings, window, Some(every));
            let case = format!("windows of {window}, every {every}, {settings:?}");
            assert_eq!(
                a.map(|x| got.store(x).counts),
                a.map(|x| want.store(x).counts),
                "{case}"
            );
            assert!(of(&want, a[1], sessions::SESSION).len() >= 2, "{case}");
            assert!(
                written.iter().all(|w| !w.lock().unwrap().is_empty()),
                "{case}"
            );
        }
    }
}

#[test]
fn a_cut_short_long_or_changed_state_is_refused_or_restores_without_a_panic() {
    let (h, [_, a], written) = swapped(two_sessions(), &[pause()], 40, Some(1));
    let written = written[1].lock().unwrap();
    refuses_broken_states(&sessions::Sessions::restorer(), h.settings(a), &written);
}

#[test]
fn only_a_proven_pause_before_loss_or_eof_ends_a_session() {
    use escapement_tickwave_decode::Cut::*;
    let (b, starts) = bits(&[dp_read(0, 1), dp_read(4, 2)]);
    for (count, partial) in [(0, false), (1, true), (4, true), (12, true), (20, true)] {
        let n = starts[1] + count;
        let rises: Vec<_> = (0..n).map(|k| 100 + k as Tick * 10).collect();
        let mut w = wire(&b[..n], &rises);
        let (h, [_, a]) = run(w.clone(), &[]).unwrap();
        let last = of(&h, a, sessions::SESSION)[0].end.unwrap();
        for boundary in [Gap, RecordingEnd] {
            for tail in [999, 1000, 1001] {
                let at = last + tail;
                w.end = at;
                w.lines[0].gaps.clear();
                if boundary == Gap {
                    w.end += 300;
                    w.lines[0].gaps.push(Span {
                        start: at,
                        end: w.end,
                    });
                }
                let (h, [_, a]) = run(w.clone(), &[("pause", ns(1000))]).unwrap();
                let proven = !partial && tail > 1000;
                for kind in [sessions::SESSION, sessions::GROUP] {
                    let items = of(&h, a, kind);
                    assert_eq!(items.len(), 1);
                    assert_eq!(
                        items[0].cut,
                        (!proven).then_some(boundary),
                        "{count} bits, tail {tail}, {boundary:?}"
                    );
                    // Complete where the pause is proven, or at the recording's end; a gap short
                    // of one leaves it incomplete. Its end is its last transfer's either way.
                    let status = match boundary {
                        Gap if !proven => Status::Incomplete(sessions::GAP_CUT),
                        _ => Status::Complete,
                    };
                    assert_eq!(
                        (items[0].end, items[0].status),
                        (Some(last), Some(status)),
                        "{count} bits, tail {tail}, {boundary:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_partial_request_survives_a_gap_across_turns_and_checkpoint_restarts() {
    let (b, starts) = bits(&[dp_read(0, 1), dp_read(4, 2), dp_read(8, 3)]);
    let rises: Vec<_> = (0..b.len()).map(|i| 100 + i as Tick * 10).collect();
    let mut w = wire(&b, &rises);
    w.lines[0].gaps.push(Span {
        start: rises[starts[1] + 4],
        end: rises[starts[2] - 1],
    });
    let settings = [("pause", ns(30))];
    for every in [None, Some(1)] {
        let (h, [_, a], _) = swapped(w.clone(), &settings, 16, every);
        let got = of(&h, a, sessions::SESSION);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].cut, Some(escapement_tickwave_decode::Cut::Gap));
        assert_eq!(got[1].cut, None);
    }
}

#[test]
fn an_unfinished_data_phase_uses_the_same_start_as_the_whole_transfer() {
    let (b, starts) = bits(&[dp_read(0, 1), dp_read(4, 2)]);
    let rises: Vec<_> = (0..b.len()).map(|i| 100 + i as Tick * 10).collect();
    let (h, [swd, _]) = run(wire(&b, &rises), &[]).unwrap();
    let ts = of(&h, swd, swd::TRANSFER);
    let elapsed = (ts[1].start - ts[0].end.unwrap()) as u64;
    let n = starts[1] + 12;
    let w = wire(&b[..n], &rises[..n]);
    for pause in [elapsed - 1, elapsed] {
        let (h, [_, a]) = run(w.clone(), &[("pause", ns(pause))]).unwrap();
        let s = of(&h, a, sessions::SESSION);
        assert_eq!(s[0].cut.is_some(), pause == elapsed);
    }
}
