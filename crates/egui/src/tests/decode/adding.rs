//! The decoders' sheet at a host's control for a new row: the list of what can have one, and the form
//! of what is taken from it, which puts it on as a whole.

use super::{
    Configuring, Decode, DecodeOptions, Duration, Harness, Instant, Others, PathBuf, Phase,
    Progress, Queryable, SWD, configured_on, configuring, counted, from_a_module, recipe, registry,
    stepped,
};
use crate::RowAsk;
use crate::icons::Mark;
use crate::sheet::Entry;
use crate::tests::{
    ADD, SHEET_STEPS, add_from_list, finished, form_open, from_host, list_open, open_form,
    remove_decoder, sheet_titled, shut_sheet, take_from_list,
};
use egui::Key;
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT, by};

const PRESET: &str = "SWD, ADIv5, MEM-AP, a stack";

fn bound(d: &Decode) -> bool {
    matches!(d.progress(), Progress::Running(_))
}

/// `recipe` bound over the recording's first millisecond of a thousand.
fn over(recipe: &str) -> Harness<'static, Configuring> {
    let mut h = configuring(recipe, 0..1_000_000);
    stepped(&mut h, "bound", bound);
    h.run_steps(2);
    h
}

/// The choices the list shows, from the top.
fn choices(h: &Harness<'_, Configuring>) -> Vec<String> {
    let mut all: Vec<_> = (h.get_all_by_role(Role::Button))
        .filter(|n| n.rect().height() == 30.0)
        .filter_map(|n| Some((n.rect().top(), n.accesskit_node().label()?)))
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    all.into_iter().map(|(_, label)| label).collect()
}

/// The middles of what is washed, from the top.
fn washes(h: &Harness<'_, Configuring>) -> Vec<f32> {
    let wash = super::palette().wash;
    (h.output().shapes.iter())
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == wash => Some(r.rect.center().y),
            _ => None,
        })
        .collect()
}

fn ids(d: &Decode) -> Vec<String> {
    d.recipe().analyses.iter().map(|a| a.id.clone()).collect()
}

/// Opened before the decode is bound, the list has the decoders once it is, its field with the focus
/// all along; shut, the focus goes back to the control that opened it, and a press on that shuts it
/// too.
#[test]
fn the_list_has_the_decoders_once_the_decode_is_bound() {
    let mut h = configuring("", 0..1_000_000);
    h.step();
    h.get_by_label(ADD).click();
    h.step();
    stepped(&mut h, "bound", bound);
    h.run_steps(SHEET_STEPS);
    assert!(list_open(&h));
    assert!(
        choices(&h).iter().any(|c| c.starts_with("SWD")),
        "{:?}",
        choices(&h)
    );
    assert!(h.get(by().role(Role::TextInput)).is_focused());
    h.key_press(Key::Escape);
    h.run_steps(SHEET_STEPS);
    assert!(!list_open(&h));
    assert!(h.get_by_label(ADD).is_focused());
    from_host(&mut h, ADD);
    assert!(list_open(&h));
    from_host(&mut h, ADD);
    assert!(!list_open(&h));
    assert!(h.get_by_label(ADD).is_focused());
}

/// Where the host loads modules, the list offers one, which only tells the host. The module's decoders
/// then lead the list, which says what came of it, and one that gives none is said why with nothing in
/// the sheet moved. A decoder of a module's takes an id of its name's last part, as a citation's parts
/// end at a slash, and its form says which file it is from.
#[test]
fn a_module_loaded_leads_the_list() {
    const LOAD: &str = "A decoder from a module…";
    let mut h = over("");
    from_host(&mut h, ADD);
    assert!(h.query_by_label(LOAD).is_none(), "not offered");
    shut_sheet(&mut h);
    h.state_mut().decoded.enable_modules(true);
    from_host(&mut h, ADD);
    let at = h.get_by_label(LOAD).rect();
    h.get_by_label(LOAD).click();
    h.run_steps(2);
    assert!(h.state_mut().decoded.take_module_asked());
    assert!(!h.state_mut().decoded.take_module_asked(), "asked once");
    assert!(list_open(&h), "for what comes of it");

    let tip = "A WASM module of decoders, for this window until it closes";
    h.get_by_label(LOAD).hover();
    // Past the pointer's rest and the delay before a tip.
    h.run_steps(60);
    assert!(h.query_by_label(tip).is_some());
    let refused = Err("it imports env.now".to_owned());
    h.state_mut().decoded.module_loaded("clock.wasm", refused);
    h.run_steps(2);
    assert!(h.query_by_label(tip).is_none(), "over what came of it");
    h.get_by_label("Couldn't load clock.wasm: it imports env.now");
    assert_eq!(h.get_by_label(LOAD).rect(), at, "nothing moved");

    let mut with = registry();
    with.decoders.push(from_a_module());
    let Configuring {
        decode, decoded, ..
    } = h.state_mut();
    decode.set_registry(decoded, with);
    decoded.module_loaded("swd.wasm", Ok(vec!["test/swd".into()]));
    h.run_steps(2);
    h.get_by_label("Loaded test/swd from swd.wasm");
    assert_eq!(choices(&h)[0], "test/swd, SWCLK SWDIO", "it leads the list");
    assert!(h.get(by().role(Role::TextInput)).is_focused());
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(sheet_titled(&h, "Add test/swd").is_some());
    h.get_by_label("from swd.wasm");
    h.get_by_label("Put it on").click();
    stepped(&mut h, "added", |d| d.recipe().analyses.len() == 1);
    let added = &h.state().decode.recipe().analyses[0];
    assert_eq!((&*added.id, &*added.decoder), ("swd", "test/swd"));
}

/// The list is filtered as one types, its field staying where it is as it shortens; what is taken has
/// its form in the same sheet, a section a decoder where it is a stack, and the arrow left of its title
/// goes back to the list, which then has it first, with nothing put on. The list has no arrow, nor has
/// the form of a decoder that is there.
#[test]
fn what_is_taken_from_the_list_has_its_form_in_the_same_sheet() {
    let mut h = over(SWD);
    from_host(&mut h, ADD);
    let at = h.get(by().role(Role::TextInput)).rect();
    h.get(by().role(Role::TextInput)).type_text("jtg");
    h.run_steps(2);
    assert_eq!(h.get(by().role(Role::TextInput)).rect(), at);
    assert_eq!(choices(&h)[0], "JTAG");
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.get(by().role(Role::TextInput)).type_text("clock");
    h.run_steps(2);
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(sheet_titled(&h, "Add Clock").is_some());
    assert!(form_open(&h) && !list_open(&h));
    let arrow = h.get_by_label("Back to the list").rect();
    let title = h.get(by().role(Role::Heading).label("Add Clock")).rect();
    let sheet = sheet_titled(&h, "Add Clock").unwrap().rect();
    assert!((0.0..16.0).contains(&(arrow.left() - sheet.left())));
    assert!(arrow.right() <= title.left() && arrow.y_range().contains(title.center().y));
    h.get_by_label("Back to the list").click();
    h.run_steps(3);
    assert!(list_open(&h) && !form_open(&h));
    assert!(h.get(by().role(Role::TextInput)).is_focused());
    assert!(h.query_by_label("Back to the list").is_none());
    assert_eq!(
        h.state().decode.recipe().analyses.len(),
        2,
        "nothing put on"
    );
    let first =
        (choices(&h).into_iter()).find(|c| ["JTAG", "cJTAG", "Clock"].contains(&c.as_str()));
    assert_eq!(first.as_deref(), Some("Clock"));
    shut_sheet(&mut h);
    take_from_list(&mut h, PRESET);
    assert!(sheet_titled(&h, "Add SWD, ADIv5, MEM-AP").is_some());
    for section in ["SWD", "ADIv5", "MEM-AP"] {
        let named = by().value(section).role(Role::Label);
        assert!(h.query_all(named).next().is_some(), "{section}'s section");
    }
    assert!(
        h.query_by_label("Name").is_none(),
        "a stack has no one name"
    );
    shut_sheet(&mut h);
    open_form(&mut h, "SWD");
    assert!(form_open(&h) && h.query_by_label("Back to the list").is_none());
}

/// Enter right after what is typed takes the first choice for it, though no frame has shown that yet.
#[test]
fn enter_right_after_typing_takes_the_first_choice_for_it() {
    let mut h = over("");
    from_host(&mut h, ADD);
    h.event(egui::Event::Text("clock".to_owned()));
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(sheet_titled(&h, "Add Clock").is_some());
}

/// A wire's list opens over the sheet each time, though its press and its release come in one frame,
/// as a quick click's between two slow frames do.
#[test]
fn a_wires_list_opens_over_the_sheet_each_time() {
    let mut h = over("");
    for time in ["first", "again"] {
        take_from_list(&mut h, "SWD");
        let chooser = h.get(by().label("SWD: SWCLK").role(Role::ComboBox)).rect();
        let click = |h: &mut Harness<'_, Configuring>, pos: egui::Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            h.event(egui::Event::PointerMoved(pos));
            h.step();
            (h.input_mut().events).extend([button(true), button(false)]);
            h.run_steps(3);
        };
        click(&mut h, chooser.center());
        let list = h.get_by_label("SWDIO (1,874 edges)").rect();
        let layer = |pos| h.ctx.layer_id_at(pos).expect("a layer").id;
        assert_ne!(layer(list.center()), layer(chooser.center()), "{time}");
        click(&mut h, list.center());
        shut_sheet(&mut h);
    }
}

/// A form starts each wire on the channel the graph shows under its name.
#[test]
fn a_form_starts_its_wires_by_the_names_the_graph_shows() {
    let mut h = over("");
    let (clk, dio) = (h.state().lanes[0], h.state().lanes[1]);
    h.state_mut().names = vec![(clk, "SWDIO"), (dio, "SWCLK")];
    h.run_steps(2);
    add_from_list(&mut h, "SWD");
    let on = |port: &str, c: &str| (port.to_owned(), recipe::Input::Channel(c.to_owned()));
    let inputs = h.state().decode.recipe().analyses[0].inputs.clone();
    assert_eq!(inputs, [on("SWCLK", "SWDIO"), on("SWDIO", "SWCLK")]);
}

/// The form says why of its own change alone: SWD added twice is refused, saying so in its form; shut,
/// neither the list nor SWD's own form says anything of it.
#[test]
fn a_form_says_why_of_its_own_change_alone() {
    const WHY: &str = "Not done: SWD on SWCLK and SWDIO is here already";
    let mut h = over("");
    add_from_list(&mut h, "SWD");
    assert!(!form_open(&h));
    add_from_list(&mut h, "SWD");
    h.get_by_label(WHY);
    assert_eq!(ids(&h.state().decode), ["swd"]);
    shut_sheet(&mut h);
    let says = |h: &Harness<'_, Configuring>| {
        let texts = crate::tests::texts_of(&h.output().shapes);
        texts.iter().any(|t| t.contains("Not done"))
    };
    assert!(!says(&h));
    from_host(&mut h, ADD);
    assert!(list_open(&h) && !says(&h));
    shut_sheet(&mut h);
    open_form(&mut h, "SWD");
    assert!(form_open(&h) && !says(&h));
}

/// The sheet lies inside a small window, and a stack's form taller than that scrolls inside it, under
/// its title.
#[test]
fn a_form_taller_than_the_window_scrolls_inside_the_sheet() {
    let (width, height) = (320.0, 300.0);
    let mut h = over("");
    take_from_list(&mut h, PRESET);
    // Small only once the form is open, as a choice past the list's foot takes no click.
    h.set_size(egui::vec2(width, height));
    h.run_steps(3);
    let title = |h: &Harness<'_, Configuring>| {
        let words = "Add SWD, ADIv5, MEM-AP";
        h.get_by_role_and_label(Role::Heading, words).rect()
    };
    let at = title(&h);
    assert!(at.left() >= 8.0 && at.top() >= 8.0, "{at:?}");
    let right = (h.get_all_by_role(Role::TextInput)).map(|n| n.rect().right());
    let right = right.fold(0.0f32, f32::max);
    assert!(right <= width - 8.0, "its fields end {right}");
    let put = |h: &Harness<'_, Configuring>| h.get_by_label("Put it on").rect();
    assert!(
        put(&h).top() > height,
        "taller than the window: {:?}",
        put(&h)
    );
    h.hover_at(egui::pos2(at.center().x, at.bottom() + 60.0));
    for _ in 0..30 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -200.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(30);
    assert!(put(&h).bottom() <= height, "{:?}", put(&h));
    assert_eq!(title(&h), at);
}

/// From nothing decoded: SWD put on with its wires on the channels of their names, ADIv5 on it, each
/// gone from the list once it is there and the preset with them, and ADIv5 taken off with what reads
/// it.
#[test]
fn decoders_are_added_stacked_and_taken_off() {
    let mut h = over("");
    add_from_list(&mut h, "SWD");
    let on = |c: &str| (c.to_owned(), recipe::Input::Channel(c.to_owned()));
    let inputs = h.state().decode.recipe().analyses[0].inputs.clone();
    assert_eq!(inputs, ["SWCLK", "SWDIO"].map(on));
    let offered = |h: &mut Harness<'_, Configuring>, words: &str| {
        from_host(h, ADD);
        let there = h.query_by_label(words).is_some();
        shut_sheet(h);
        there
    };
    add_from_list(&mut h, "ADIv5 on SWD");
    assert!(!offered(&mut h, "ADIv5 on SWD"), "offered once");
    add_from_list(&mut h, "MEM-AP on ADIv5");
    assert!(!offered(&mut h, "MEM-AP on ADIv5"), "offered once");
    assert_eq!(ids(&h.state().decode), ["swd", "adiv5", "mem-ap"]);
    stepped(&mut h, "decoded", finished);
    let there = counted(&h.state().decode);
    let names: Vec<_> = there.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["SWD", "ADIv5", "MEM-AP"]);
    assert!(there.iter().all(|(_, n)| *n > 0), "{there:?}");
    // The window derived again since, so it draws the analyses added too.
    stepped(&mut h, "the window drawn with MEM-AP", |d| {
        matches!(&d.lock().phase, Phase::Running(r) if r.chains[0].drawn.as_ref()
            .is_some_and(|c| r.host.window_run(c.id, r.lanes[2].id).is_some()))
    });
    assert!(!offered(&mut h, PRESET), "each of its decoders is here");
    remove_decoder(&mut h, "ADIv5");
    stepped(&mut h, "bound again", bound);
    assert_eq!(ids(&h.state().decode), ["swd"]);
    h.run_steps(2);
    assert!(offered(&mut h, PRESET), "offered again");
}

/// The channels a host hides lead the list, all of them together first, and under the list are the
/// host's own ways to a row: each is given to the host, and the sheet shuts.
#[test]
fn hidden_channels_and_the_hosts_own_rows_are_the_hosts_to_make() {
    const OWN: &str = "Add a recording to this one…";
    let mut h = over("");
    let hidden = h.state().lanes.clone();
    h.state_mut().names = vec![(hidden[1], "DATA")];
    h.state_mut().others = Some(Others {
        hidden: hidden.clone(),
        own: vec![
            Entry::new(Mark::File, "A channel worked out from others…"),
            Entry::new(Mark::File, OWN),
        ],
    });
    let all = "All 2 hidden channels";
    for (words, asked) in [
        ("DATA, hidden now", RowAsk::Shown(vec![hidden[1]])),
        (all, RowAsk::Shown(hidden.clone())),
        (OWN, RowAsk::Own(1)),
    ] {
        from_host(&mut h, ADD);
        let led = [all, "SWCLK, hidden now", "DATA, hidden now"];
        assert_eq!(choices(&h)[..3], led);
        let at = h.get_by_label(words).rect().center();
        crate::tests::click(&mut h, at);
        h.run_steps(3);
        assert_eq!(h.state_mut().asked.take(), Some(asked));
        assert!(!list_open(&h), "{words}");
        assert!(h.get_by_label(ADD).is_focused(), "{words}");
    }
    h.run_steps(3);
    assert_eq!(h.state().asked, None, "asked once");

    from_host(&mut h, ADD);
    h.event(egui::Event::Text("DATA".to_owned()));
    h.key_press(Key::Enter);
    h.run_steps(3);
    let asked = h.state_mut().asked.take();
    assert_eq!(asked, Some(RowAsk::Shown(vec![hidden[1]])));
    assert!(!list_open(&h), "Enter isn't its control's too");
}

/// What is typed finds the ways under the list too, which all stay: where no choice matches, the best
/// of them that can be pressed is lit and Enter takes it, and nothing is said to match only where none
/// does.
#[test]
fn typing_finds_the_ways_under_the_list_where_no_choice_matches() {
    const OUT: &str = "A channel worked out from others…";
    const LOAD: &str = "A decoder from a module…";
    let mut h = over("");
    h.state_mut().decoded.enable_modules(true);
    let own = [
        Entry::new(Mark::File, "Add a recording to this one…"),
        Entry::new(Mark::File, "Add a Logic 2 export to this one…").off(Some("Not now")),
        Entry::new(Mark::File, OUT),
    ];
    let hidden = vec![];
    h.state_mut().others = Some(Others {
        hidden,
        own: own.to_vec(),
    });
    from_host(&mut h, ADD);
    let typed = |h: &mut Harness<'_, Configuring>, words: &str| {
        h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
        h.event(egui::Event::Text(words.to_owned()));
        h.run_steps(2);
    };
    let lit = |h: &Harness<'_, Configuring>| -> Vec<&str> {
        let washed = washes(h);
        let on = |words: &&str| washed.contains(&h.get_by_label(words).rect().center().y);
        let ways = ["Add a recording to this one…", OUT, LOAD];
        ways.into_iter().filter(on).collect()
    };
    let none = |h: &Harness<'_, Configuring>| h.query_by_label("Nothing matches").is_some();
    for (words, led, way) in [
        ("zzqq", None, None),
        ("logic 2 export", None, None),
        // Both a decoder's and the module's.
        ("de", Some("UART, both directions, 2 decoders"), None),
        ("worked", None, Some(OUT)),
        ("module", None, Some(LOAD)),
    ] {
        typed(&mut h, words);
        assert_eq!(choices(&h).first().map(String::as_str), led, "{words}");
        assert_eq!(lit(&h), Vec::from_iter(way), "{words}");
        assert_eq!(none(&h), led.or(way).is_none(), "{words}");
    }
    h.key_press(Key::Enter);
    h.run_steps(2);
    assert!(h.state_mut().decoded.take_module_asked());
    assert!(list_open(&h) && h.state().asked.is_none());

    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("worked".to_owned()));
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(h.state_mut().asked.take(), Some(RowAsk::Own(2)));
    assert!(!list_open(&h));
}

/// The decoders without rows come after the channels hidden, whose count leaves them out; what is typed
/// finds them by their name and as hidden, and one taken has its rows again.
#[test]
fn a_hidden_decoder_is_in_the_list_and_comes_back_from_it() {
    let mut h = over(SWD);
    let hidden = h.state().lanes.clone();
    h.state_mut().others = Some(Others {
        hidden,
        own: vec![],
    });
    let hide = |h: &mut Harness<'_, Configuring>| h.state_mut().decoded.hide(vec!["swd".into()]);
    hide(&mut h);
    let led = [
        "All 2 hidden channels",
        "SWCLK, hidden now",
        "SWDIO, hidden now",
        "SWD, hidden now",
    ];
    for (typed, finds) in [("", &led[..]), ("hidden", &led), ("swd", &led[2..])] {
        hide(&mut h);
        from_host(&mut h, ADD);
        h.get(by().role(Role::TextInput)).type_text(typed);
        h.run_steps(2);
        let there = choices(&h);
        let found = led.iter().filter(|words| there.iter().any(|c| c == *words));
        assert_eq!(found.collect::<Vec<_>>(), finds.iter().collect::<Vec<_>>());
        assert!(!typed.is_empty() || there[..4] == led, "{there:?}");
        h.get_by_label(led[3]).click();
        h.run_steps(SHEET_STEPS);
        assert_eq!(h.state().decoded.hidden(), [""; 0]);
        assert_eq!(h.state_mut().asked.take(), None);
        assert!(!list_open(&h) && h.get_by_label(ADD).is_focused());
    }
}

/// SPI's form starts on as many data lines as the recording has, shows the wires of as many as are
/// chosen, and is put on only once each of them has a channel.
#[test]
fn spis_form_shows_the_data_lines_chosen_and_waits_for_each() {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/decoders/spi.tickwave");
    let options = DecodeOptions::default();
    let mut h = configured_on(path, (0..6).collect(), "", 0..60_000, options);
    stepped(&mut h, "bound", bound);
    h.run_steps(2);
    take_from_list(&mut h, "SPI");
    let holds = |h: &Harness<'_, Configuring>, name: &str| {
        let node = h.query(by().label(name).role(Role::ComboBox))?;
        node.accesskit_node().value()
    };
    let choose = |h: &mut Harness<'_, Configuring>, name: &str, of: &str| {
        h.get(by().label(name).role(Role::ComboBox)).click();
        h.run_steps(4);
        h.get(by().label(of).role(Role::Button)).click();
        h.run_steps(4);
    };
    let waits =
        |h: &Harness<'_, Configuring>| h.get_by_label("Put it on").accesskit_node().is_disabled();
    for (wire, on) in [
        ("Data lines", "4"),
        ("SPI: MOSI, IO0", "MOSI"),
        ("SPI: MISO, IO1", "MISO"),
        ("SPI: IO2", "IO2"),
        ("SPI: IO3", "IO3"),
    ] {
        assert_eq!(holds(&h, wire).as_deref(), Some(on), "{wire}");
    }
    assert_eq!(holds(&h, "SPI: IO4"), None);
    assert!(!waits(&h));

    choose(&mut h, "Data lines", "2");
    assert_eq!(holds(&h, "SPI: IO2"), None);
    assert!(!waits(&h));
    choose(&mut h, "Data lines", "4");
    assert_eq!(holds(&h, "SPI: IO3").as_deref(), Some("none"));
    let lacks = "Data lines takes 2, 4 or 8 lines: for 4, IO2 and IO3 need a channel each";
    assert!(h.query_by_label(lacks).is_some());
    assert!(waits(&h));
    // Enter in a field waits as the button does.
    crate::tests::type_setting(&mut h, "Name", "Flash");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(form_open(&h) && ids(&h.state().decode).is_empty());
    choose(&mut h, "Data lines", "2");
    assert!(!waits(&h));
    h.get_by_label("Put it on").click();
    stepped(&mut h, "decoded", finished);
    let added = &h.state().decode.recipe().analyses[0];
    assert_eq!(added.label.as_deref(), Some("Flash"));
}

/// The list says why no decoder can be added where the decode couldn't start, and what the host has
/// for a row is there still.
#[test]
fn the_list_says_why_no_decoder_can_be_added() {
    let gone = PathBuf::from("no such recording.tickwave");
    let mut h = over("");
    let ctx = h.ctx.clone();
    h.state_mut().decode = std::sync::Arc::new(Decode::start(
        &ctx,
        DecodeOptions::default(),
        registry(),
        recipe::Recipe::default(),
        super::opening(gone),
    ));
    h.state_mut().others = Some(Others {
        hidden: vec![h.state().lanes[0]],
        own: vec![],
    });
    from_host(&mut h, ADD);
    let t = Instant::now();
    while h.query_by_label_contains("Decoders: ").is_none() {
        assert!(t.elapsed() < Duration::from_secs(20), "why");
        h.step();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(choices(&h), ["SWCLK, hidden now"]);
}
