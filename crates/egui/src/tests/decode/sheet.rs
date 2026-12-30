//! The decoders' sheet at a decoder's name: its form, which has the decode take a choice as it is made,
//! and what is typed on Enter, as its field is left or as the sheet is shut.

use super::{
    Configuring, Decode, Duration, Harness, Instant, Phase, Progress, Queryable, Recipe, SWD,
    Setting, SettingId, configuring, offers, recipe, stepped,
};
use crate::tests::{
    ADD, finished, form_open, from_host, in_the_column, more, open_form, set_in_form, shut_sheet,
    type_setting,
};
use egui::accesskit::Role;
use egui::{Key, Rect};
use egui_kittest::Node;
use egui_kittest::kittest::{NodeT, by};

pub(super) const TURNAROUND: &str = "Turnaround cycles";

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

/// `over`, its pass at its end, with the form of `label` open.
fn form(recipe: &str, label: &str) -> Harness<'static, Configuring> {
    let mut h = over(recipe);
    stepped(&mut h, "decoded", finished);
    h.run_steps(2);
    open_form(&mut h, label);
    assert!(form_open(&h));
    h
}

fn control<'a>(h: &'a Harness<'_, Configuring>, role: Role, name: &'a str) -> Node<'a> {
    h.get(by().label(name).role(role))
}

fn says(h: &Harness<'_, Configuring>, words: &str) -> bool {
    h.query_by_label_contains(words).is_some()
}

/// SWD's turnaround as bound.
pub(super) fn turnaround(d: &Decode) -> Option<i64> {
    match &d.lock().phase {
        Phase::Running(r) => r.host.settings(r.lanes[0].id).int(SettingId(0)).ok(),
        _ => None,
    }
}

/// The channel each wire of the first decoder is on.
fn wires(h: &Harness<'_, Configuring>) -> Vec<(String, String)> {
    let inputs = h.state().decode.recipe().analyses[0].inputs.clone();
    let on = |input| match input {
        recipe::Input::Channel(c) => c,
        recipe::Input::Analysis(a) => a,
    };
    inputs.into_iter().map(|(port, i)| (port, on(i))).collect()
}

/// `to` taken from the list of the chooser `name`.
fn choose(h: &mut Harness<'_, Configuring>, name: &str, to: &str) {
    control(h, Role::ComboBox, name).click();
    h.run_steps(4);
    control(h, Role::Button, to).click();
    h.run_steps(4);
}

/// The wires' names, choosers and small traces are in a column each, and the settings two to a row,
/// each under its name.
#[test]
fn a_forms_wires_are_in_columns_and_its_settings_two_to_a_row() {
    let mut h = over(SWD);
    // A host's buttons may be taller than its fields.
    (h.ctx).all_styles_mut(|s| s.spacing.button_padding = egui::vec2(11.0, 7.0));
    open_form(&mut h, "SWD");
    // The form's own, not the graph's names or the names of its fields.
    let words = |name: &str| -> Rect {
        let all = h.query_all(by().value(name).role(Role::Label));
        let mut all: Vec<_> = all.map(|n| n.rect()).collect();
        all.sort_by(|a, b| b.left().total_cmp(&a.left()));
        all[0]
    };
    let names = ["SWCLK", "SWDIO"].map(words);
    let choosers = ["SWD: SWCLK", "SWD: SWDIO"].map(|w| control(&h, Role::ComboBox, w).rect());
    for k in 0..2 {
        assert_eq!(names[k].left(), names[0].left());
        assert_eq!(choosers[k].x_range(), choosers[0].x_range());
        assert_eq!(choosers[k].height(), choosers[0].height());
        let off = names[k].center().y - choosers[k].center().y;
        assert!(off.abs() <= 1.0, "{off} off its chooser");
    }
    let [first, second, third] =
        [TURNAROUND, "Overrun detection", "Ignore pulses under"].map(words);
    assert_eq!(first.top(), second.top());
    assert_eq!(first.left(), third.left());
    assert!(first.right() < second.left() && first.bottom() < third.top());
    let field = control(&h, Role::TextInput, TURNAROUND).rect();
    assert_eq!(field.left(), first.left());
    assert!(first.bottom() < field.top() && field.right() < second.left());
    // The traces end where the name's field does.
    let end = control(&h, Role::TextInput, "Name").rect().right();
    let trace = |k: usize| choosers[k].right()..=end;
    let drawn = |h: &Harness<'_, Configuring>, k: usize| -> Rect {
        (super::super::flat(&h.output().shapes).iter())
            .filter(|s| choosers[k].y_range().contains(s.clip_rect.center().y))
            .filter(|s| trace(k).contains(&s.clip_rect.center().x) && s.clip_rect.width() < 140.0)
            .fold(Rect::NOTHING, |all, s| all.union(s.clip_rect))
    };
    let t = Instant::now();
    while (0..2).any(|k| !drawn(&h, k).is_positive()) {
        assert!(t.elapsed() < Duration::from_secs(20), "the traces");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    for k in 0..2 {
        assert!(drawn(&h, k).width() > 90.0, "{:?}", drawn(&h, k));
        assert!((drawn(&h, k).right() - end).abs() <= 1.0);
    }
}

/// A wire's chooser names each channel with its edges and has the decoder on another at once, its
/// form still open and the focus still on it. On the other wire's channel nothing decodes, and the
/// form says why.
#[test]
fn a_wires_channel_is_taken_as_it_is_chosen() {
    let mut h = form(SWD, "SWD");
    choose(&mut h, "SWD: SWCLK", "SWDIO (1,874 edges)");
    let on = |port: &str, c: &str| (port.to_owned(), c.to_owned());
    assert_eq!(wires(&h), [on("SWCLK", "SWDIO"), on("SWDIO", "SWDIO")]);
    assert!(form_open(&h));
    let t = Instant::now();
    while !says(&h, "SWCLK and SWDIO are on the same channel, SWDIO.") {
        h.step();
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "why it decodes nothing"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let chosen = control(&h, Role::ComboBox, "SWD: SWCLK").accesskit_node();
    assert_eq!(chosen.value().as_deref(), Some("SWDIO"));
}

/// With the graph showing the channels under other names, a wire's chooser shows them so, while the
/// decoder reads the channel by its own; the form names it as the chooser does.
#[test]
fn a_wire_shows_its_channel_by_the_name_the_graph_shows() {
    let mut h = over(SWD);
    let (clk, dio) = (h.state().lanes[0], h.state().lanes[1]);
    h.state_mut().names = vec![(clk, "CLOCK"), (dio, "DATA")];
    h.run_steps(2);
    open_form(&mut h, "SWD");
    let chosen = ["SWD: SWCLK", "SWD: SWDIO"].map(|wire| {
        let chooser = control(&h, Role::ComboBox, wire);
        chooser.accesskit_node().value()
    });
    assert_eq!(chosen, ["CLOCK", "DATA"].map(|c| Some(c.to_owned())));
    choose(&mut h, "SWD: SWCLK", "DATA (1,874 edges)");
    assert_eq!(wires(&h)[0].1, "SWDIO", "read by its own name");
    let t = Instant::now();
    while !says(&h, "SWCLK and SWDIO are on the same channel, DATA.") {
        h.step();
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "why it decodes nothing"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Where the graph shows two channels under one name, the form names each by its own, which tells
/// them apart.
#[test]
fn channels_shown_alike_are_named_by_their_own_names() {
    let one = "[[decode]]\nid = \"swd\"\ndecoder = \"swd\"\nversion = 1\n\
               inputs = { SWCLK = \"SWDIO\", SWDIO = \"SWDIO\" }\n";
    let mut h = over(one);
    let (clk, dio) = (h.state().lanes[0], h.state().lanes[1]);
    h.state_mut().names = vec![(clk, "WIRE"), (dio, "WIRE")];
    stepped(&mut h, "decoded", finished);
    h.run_steps(2);
    open_form(&mut h, "SWD");
    assert!(says(&h, "SWCLK and SWDIO are on the same channel, SWDIO."));
}

/// Escape while one of a form's lists is open closes the list alone; pressed again, it shuts the
/// sheet, and the focus goes back to the name that opened it.
#[test]
fn escape_closes_a_forms_list_before_the_sheet() {
    let mut h = form(SWD, "SWD");
    control(&h, Role::ComboBox, "SWD: SWCLK").click();
    h.run_steps(2);
    let list = |h: &Harness<'_, Configuring>| h.query_by_label("SWDIO (1,874 edges)").is_some();
    assert!(list(&h));
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!list(&h) && form_open(&h));
    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(!form_open(&h));
    assert!(in_the_column(&h, "SWD").is_focused());
}

/// A press on the name whose form is open shuts it.
#[test]
fn a_decoders_name_shuts_the_form_it_opened() {
    let mut h = form(SWD, "SWD");
    in_the_column(&h, "SWD").click();
    h.run_steps(3);
    assert!(!form_open(&h));
}

/// The form's line on its pass is present's, as a view's is.
#[test]
fn a_forms_pass_line_is_presents() {
    let h = form(SWD, "SWD");
    h.get_by_label("decoded: 191 items");
}

/// Each setting is under its label, its key on hover, over its default; and where the value differs
/// from the recording's tables, over theirs. What it does is under More, with the decoder it is of.
#[test]
fn a_setting_says_its_default_the_recordings_value_and_what_it_does() {
    let mut h = form(SWD, "SWD");
    h.get_by_label("default 1");
    assert!(!says(&h, "recording's: "));
    let does = "The turnaround in cycles where the recording starts, until a DLCR write or a line \
                reset changes it.";
    assert!(!says(&h, does));
    more(&mut h);
    h.get_by_label(does);
    h.get_by_label("swd decoder, version 1");
    assert!(
        h.query_by_label("turnaround").is_none(),
        "its key on hover alone"
    );
    // Typed, nothing comes or goes under the pointer.
    let was = h.get_by_label("Take it off").rect();
    type_setting(&mut h, TURNAROUND, "2");
    let off = h.get_by_label("Take it off").rect();
    assert_eq!(off, was);
    assert!(!says(&h, "recording's: "));
    h.key_press(Key::Enter);
    h.run_steps(3);
    h.get_by_label("recording's: 1");
    assert!(control(&h, Role::TextInput, TURNAROUND).is_focused());
    type_setting(&mut h, TURNAROUND, "1");
    h.key_press(Key::Enter);
    h.run_steps(3);
    assert!(!says(&h, "recording's: "));
}

/// What is typed is made as its field is left, and as the sheet is shut by a press off it; Escape
/// lets go of it.
#[test]
fn what_is_typed_is_made_unless_escape_shuts_the_sheet() {
    let mut h = form(SWD, "SWD");
    type_setting(&mut h, TURNAROUND, "2");
    h.run_steps(5);
    assert_eq!(turnaround(&h.state().decode), Some(1), "while it is typed");
    control(&h, Role::TextInput, "Ignore pulses under").focus();
    h.run_steps(5);
    assert_eq!(turnaround(&h.state().decode), Some(2), "its field left");
    type_setting(&mut h, TURNAROUND, "3");
    let off = h.ctx.content_rect().right_bottom() - egui::vec2(20.0, 300.0);
    crate::tests::click(&mut h, off);
    h.run_steps(5);
    assert!(!form_open(&h));
    assert_eq!(turnaround(&h.state().decode), Some(3), "a press off it");
    open_form(&mut h, "SWD");
    type_setting(&mut h, TURNAROUND, "4");
    shut_sheet(&mut h);
    h.run_steps(5);
    assert!(!form_open(&h));
    assert_eq!(turnaround(&h.state().decode), Some(3), "Escape");
    open_form(&mut h, "SWD");
    let field = control(&h, Role::TextInput, TURNAROUND).accesskit_node();
    assert_eq!(field.value().as_deref(), Some("3"));
}

/// What a setting doesn't take is refused, saying what it takes, its form open and the focus back on
/// it once; and where the sheet was shut on it, the plot says so.
#[test]
fn a_value_that_a_setting_doesnt_take_is_refused() {
    let mut h = form(SWD, "SWD");
    let why = "Not done: Turnaround cycles: ";
    type_setting(&mut h, TURNAROUND, "soon");
    let other = |h: &mut Harness<'_, Configuring>| {
        control(h, Role::TextInput, "Ignore pulses under").focus();
        h.run_steps(5);
    };
    other(&mut h);
    assert!(says(&h, why));
    assert!(control(&h, Role::TextInput, TURNAROUND).is_focused());
    other(&mut h);
    assert!(
        !control(&h, Role::TextInput, TURNAROUND).is_focused(),
        "told once"
    );
    assert_eq!(turnaround(&h.state().decode), Some(1));
    shut_sheet(&mut h);
    let said = |h: &Harness<'_, Configuring>| {
        let texts = crate::tests::texts_of(&h.output().shapes);
        texts.iter().any(|t| t.starts_with(why))
    };
    assert!(!said(&h));
    open_form(&mut h, "SWD");
    assert!(!says(&h, "Not done"), "said again");
    type_setting(&mut h, TURNAROUND, "soon");
    let off = h.ctx.content_rect().right_bottom() - egui::vec2(20.0, 300.0);
    crate::tests::click(&mut h, off);
    h.run_steps(5);
    assert!(!form_open(&h));
    assert!(said(&h), "{:?}", crate::tests::texts_of(&h.output().shapes));
}

/// "Take it off" takes off the decoder and what reads it, once, however often it is pressed before the
/// decode has answered.
#[test]
fn take_it_off_takes_off_one_decoder() {
    let two = SWD
        .replace("id = \"swd\"", "id = \"again\"")
        .replace("SWD\"\nin", "Again\"\nin");
    let two = format!(
        "{SWD}\n{}",
        two.split("\n[[decode]]\nid = \"adi\"").next().unwrap()
    );
    let mut h = form(&two, "SWD");
    let at = h.get_by_label("Take it off").rect().center();
    h.hover_at(at);
    h.step();
    for _ in 0..2 {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        h.input_mut().events.extend([button(true), button(false)]);
        h.step();
    }
    h.run_steps(5);
    let ids: Vec<_> = (h.state().decode.recipe().analyses.into_iter())
        .map(|a| a.id)
        .collect();
    assert_eq!(ids, ["again"]);
    assert!(!form_open(&h));
}

/// A form shut with nothing changed in it changes nothing: no chain decodes again, and the reader's
/// settings that "Use the recording's settings" kept stay kept.
#[test]
fn a_form_shut_with_nothing_changed_changes_nothing() {
    let mut h = form(SWD, "SWD");
    set_in_form(&mut h, "SWD", (TURNAROUND, "2"));
    from_host(&mut h, "Use the recording's settings");
    stepped(&mut h, "the recording's", |d| {
        d.recipe() == Recipe::parse(SWD).unwrap()
    });
    stepped(&mut h, "decoded", finished);
    h.run_steps(2);
    assert!(offers(&h, "Use my settings"), "the reader's kept");
    let runs = |d: &Decode| match &d.lock().phase {
        Phase::Running(r) => (r.lanes.iter()).map(|l| r.host.run_id(l.id)).collect(),
        _ => vec![],
    };
    let old = runs(&h.state().decode);
    // The value it has typed over itself, and taken.
    set_in_form(&mut h, "SWD", (TURNAROUND, "1"));
    h.run_steps(3);
    assert_eq!(runs(&h.state().decode), old, "no chain decoded again");
    assert!(offers(&h, "Use my settings"), "the reader's still kept");
}

#[test]
fn a_time_setting_is_typed_with_its_unit_and_kept_in_ticks() {
    use escapement_tickwave_decode::Time;
    let mut h = over(super::SESSIONS);
    let pause = |d: &Decode| match &d.lock().phase {
        Phase::Running(r) => {
            let b = r.host.settings(r.lanes[1].id);
            b.time(SettingId(0)).ok().zip(b.tick())
        }
        _ => None,
    };
    let (ticks, tick) = pause(&h.state().decode).unwrap();
    assert_eq!(Some(ticks), Time::ms(20).ticks(tick));
    let ticks = |h: &Harness<'_, Configuring>| pause(&h.state().decode).map(|p| p.0);
    let settings = |h: &Harness<'_, Configuring>| {
        let recipe = h.state().decode.recipe();
        recipe.analyses[1].settings.clone()
    };
    open_form(&mut h, "SWD sessions");
    let typed = |h: &mut Harness<'_, Configuring>, text: &str| {
        type_setting(h, "Pause between sessions", text);
        h.key_press(Key::Enter);
        h.run_steps(3);
    };
    typed(&mut h, "1.5 us");
    assert_eq!(ticks(&h), Time::ns(1500).ticks(tick));
    let kept = Setting::Time(Time::ns(1500));
    assert_eq!(settings(&h), [("pause".to_owned(), kept)]);
    typed(&mut h, "soon");
    assert_eq!(ticks(&h), Time::ns(1500).ticks(tick));
    let takes = "A number and its unit: s, ms, us, ns or ps.";
    h.get_by_label(&format!("Not done: Pause between sessions: {takes}"));
    typed(&mut h, "20 ms");
    assert_eq!(ticks(&h), Time::ms(20).ticks(tick));
    assert_eq!(settings(&h), [], "its default, which the recipe leaves out");
}

/// A decoder is called what is typed at the top of its form, on its track and in its form's title,
/// and by its own name where nothing is.
#[test]
fn a_decoder_is_called_what_is_typed_in_its_form() {
    let mut h = form(SWD, "ADIv5");
    type_setting(&mut h, "Name", "Debug port");
    h.key_press(Key::Enter);
    h.run_steps(5);
    in_the_column(&h, "Debug port");
    let label = |h: &Harness<'_, Configuring>| h.state().decode.recipe().analyses[1].label.clone();
    assert_eq!(label(&h).as_deref(), Some("Debug port"));
    assert!(form_open(&h), "the sheet stands at its name still");
    control(&h, Role::TextInput, "Name").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.key_press(Key::Backspace);
    h.key_press(Key::Enter);
    h.run_steps(5);
    in_the_column(&h, "ADIv5");
    assert_eq!(label(&h), None);
}

/// A decoder's settings go to the recording's and back to the reader's in its form, and no other
/// decoder's with them.
#[test]
fn a_forms_settings_go_to_the_recordings_and_back() {
    let recorded = SWD.replacen(
        "version = 1\n",
        "version = 1\nsettings = { turnaround = 1 }\n",
        1,
    );
    let mut h = form(&recorded, "SWD");
    let way = |h: &Harness<'_, Configuring>, words: &str| {
        let node = control(h, Role::Button, words).accesskit_node();
        let on = node.toggled() == Some(egui::accesskit::Toggled::True);
        (on, !node.is_disabled())
    };
    assert_eq!(way(&h, "the recording's"), (true, true));
    assert_eq!(way(&h, "yours"), (false, false));
    type_setting(&mut h, TURNAROUND, "2");
    h.key_press(Key::Enter);
    h.run_steps(5);
    assert_eq!(way(&h, "yours"), (true, true));
    for (words, value) in [("the recording's", 1), ("yours", 2)] {
        control(&h, Role::Button, words).click();
        h.run_steps(5);
        assert_eq!(turnaround(&h.state().decode), Some(value), "{words}");
        assert_eq!(way(&h, words), (true, true));
    }
}

/// The form of a decoder that a change of the host's took off shuts.
#[test]
fn a_form_whose_decoder_is_gone_shuts() {
    let mut h = form(SWD, "ADIv5");
    h.state_mut().decoded.decoders.change = Some(crate::decode::Change::Remove(1));
    stepped(&mut h, "taken off", |d| d.recipe().analyses.len() == 1);
    h.run_steps(5);
    assert!(!form_open(&h));
    // The sheet is there for the next.
    from_host(&mut h, ADD);
    assert!(crate::tests::list_open(&h));
}

/// Two decoders with a setting of the same name each take their own.
#[test]
fn the_decoders_of_a_stack_have_their_own_settings() {
    let (mut h, _dir) = super::uart();
    super::super::take_from_list(&mut h, "UART, both directions, 2 decoders");
    let rates = |h: &Harness<'_, Configuring>| -> Vec<Rect> {
        let all = h.query_all(by().label("Baud rate").role(Role::TextInput));
        all.map(|n| n.rect()).collect()
    };
    let second = rates(&h)[1];
    crate::tests::click(&mut h, second.center());
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    h.event(egui::Event::Text("9600".to_owned()));
    h.run_steps(2);
    h.key_press(Key::Enter);
    stepped(&mut h, "added", |d| d.recipe().analyses.len() == 2);
    let given = |k: usize| h.state().decode.recipe().analyses[k].settings.clone();
    assert_eq!(given(0), []);
    let names: Vec<_> = given(1).into_iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["baud"]);
}
