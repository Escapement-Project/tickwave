//! The host's notes in the shelf: the card of one and what its arrows go through, a note being
//! written with the ways out of it, and the notes on an item's card.

use std::ops::Range;

use super::shelf::{drawn, heading, items};
use super::*;
use crate::WrittenNote;
use crate::shelf::{
    Asks, By, FormAsk, List, Note, NoteCard, NoteForm, Notes, Shelf, Writes, Writing, Written,
};
use egui::accesskit::Role;
use egui::{Id, Key, Modifiers};
use egui_kittest::kittest::{NodeT, by};
use escapement_tickwave_decoders::swd;
use escapement_tickwave_format::annotations::Annotation;

type H = Harness<'static, Host>;

/// A window with notes of its own, which it does as its reader asks with.
struct Host {
    viewer: Viewer,
    state: ViewState,
    decode: Decode,
    decoded: DecodeState,
    shelf: ShelfState,
    lanes: Vec<usize>,
    rows: Vec<Note>,
    chosen: Option<usize>,
    figures: Vec<(usize, String)>,
    /// The notes that somebody else than the reader wrote.
    by: Vec<(usize, By)>,
    form: Option<NoteForm>,
    /// What was asked of the form, and to have written.
    asked: Vec<FormAsk>,
    writes: Vec<Writes>,
}

/// Six notes, in time: two with no kind, and four of one kind, one of which another stands for. Two
/// of those lie over the first transfer, the later in the list by its name.
fn notes() -> Vec<Note> {
    let transfers: Vec<_> = (items("swd").into_iter())
        .filter(|i| i.id.kind == swd::TRANSFER)
        .take(3)
        .collect();
    let of = |k: usize| transfers[k].start..transfers[k].end.unwrap();
    let citation = {
        let all = kept();
        let schema = &all.definition(all.index("swd").unwrap()).schema;
        escapement_tickwave_decode::citation("swd", schema, &transfers[0].id)
    };
    let note = |words: &str, kind: Option<&str>, at: Range<i64>| Note {
        id: Some(Id::unique(words)),
        words: words.into(),
        searched: words.into(),
        kind: kind.map(str::to_owned),
        at: Some(at),
        ..Note::default()
    };
    let first = of(0);
    vec![
        note("Before", None, first.start - 9_000..first.start - 1_000),
        note("In it", Some("bus"), first.start..first.start + 500),
        Note {
            names: Some(citation),
            ..note("The access", Some("bus"), first)
        },
        Note {
            named: true,
            ..note("Stood for", Some("bus"), of(1))
        },
        note("Between", None, of(1)),
        note("Last", Some("bus"), of(2)),
    ]
}

fn noted(size: egui::Vec2) -> H {
    let rec = open();
    let lanes = vec![rec.channel("SWCLK").unwrap(), rec.channel("SWDIO").unwrap()];
    let ctx = egui::Context::default();
    let rows = notes();
    let ends = [&rows[0], &rows[5]].map(|n| n.at.clone().unwrap());
    let host = Host {
        viewer: Viewer::open(&ctx, &fixture()).unwrap(),
        state: ViewState {
            window: Window::At(ends[0].start - 10_000..ends[1].end + 10_000),
            ..ViewState::default()
        },
        decode: decoding(&ctx, SWD),
        decoded: opened(SWD),
        shelf: ShelfState::default(),
        lanes,
        rows,
        chosen: None,
        figures: vec![],
        by: vec![],
        form: None,
        asked: vec![],
        writes: vec![],
    };
    let mut h = Harness::builder()
        .with_size(size)
        .build_ui_state(draw, host);
    until(&mut h, "decoded", |v| finished(&v.decode));
    h.run_steps(3);
    h
}

fn until(h: &mut H, what: &str, done: impl Fn(&Host) -> bool) {
    let t = Instant::now();
    while !done(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "{what}");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn draw(ui: &mut egui::Ui, v: &mut Host) {
    let palette = palette();
    let room = v.shelf.room(ui.max_rect());
    let written = v.form.as_ref().map(so_far);
    let r = ui
        .scope_builder(egui::UiBuilder::new().max_rect(room.above), |ui| {
            let graph = Graph::lanes_only(&v.viewer, &mut v.state, &palette)
                .lanes(&v.lanes)
                .motion(false)
                .writing(written.as_ref());
            ui.add(graph.decoded(&v.decode, &mut v.decoded).shelved())
        })
        .inner;
    let Some(shown) = Graph::shown(&r) else {
        return;
    };
    let card = v.chosen.map(|n| NoteCard {
        heading: v.rows[n].words.clone(),
        when: ("377 ms".into(), Some("0.05 ms".into())),
        reads: Some("SWCLK 4 MHz".into()),
        text: Some("Why it matters".into()),
        figures: vec![("id".into(), format!("note-{n}"))],
        channels: vec![0],
        by: (v.by.iter().find(|(of, _)| *of == n)).map_or(By::Reader, |&(_, by)| by),
        off: None,
    });
    let notes = Notes {
        rows: &v.rows,
        generation: 1,
        chosen: v.chosen,
        card: card.as_ref(),
        figures: &v.figures,
        may_write: Some(Ok(())),
        more: None,
    };
    let writing = v.form.as_mut().map(|form| Writing {
        form,
        id: "from-its-words",
        figures: &[],
    });
    let asks = Shelf::new(&palette, &mut v.shelf, &v.viewer, &shown, r.id)
        .decoded(&v.decode, &mut v.decoded)
        .notes(notes)
        .measures(true)
        .writing(writing)
        .show(ui, room);
    v.does(asks);
}

fn so_far(form: &NoteForm) -> WrittenNote {
    let note = form.note();
    WrittenNote {
        annotation: note.start.map(|start| Annotation {
            id: String::new(),
            source: None,
            target: None,
            start,
            end: note.end,
            channels: note.channels,
            label: Some("so far".into()),
            kind: None,
            text: None,
            paint: None,
            measure: None,
            values: None,
        }),
        instead: vec![],
        changes: None,
        role: None,
    }
}

impl Host {
    fn does(&mut self, asks: Asks) {
        if let Some(n) = asks.note {
            self.chosen = Some(n);
            self.shelf.show_note(true);
        }
        if asks.note_shut {
            self.chosen = None;
        }
        self.asked.extend(asks.form);
        self.writes.extend(asks.writes);
    }
}

/// Note `n` chosen, its card there.
fn choose(h: &mut H, n: usize) {
    h.state_mut().chosen = Some(n);
    h.state_mut().shelf.show_note(true);
    h.run_steps(3);
    assert_eq!(heading(h), h.state().rows[n].words);
}

/// A new note begun over the third.
fn begin(h: &mut H) {
    let at = h.state().rows[2].at.clone().unwrap();
    let channels = h.state().viewer.recording(|r| r.channels().to_vec());
    let note = Written {
        start: Some(at.start),
        end: Some(at.end),
        ..Written::default()
    };
    h.state_mut().form = Some(NoteForm::new(note, None, &channels));
    h.run_steps(3);
}

fn press(h: &mut H, name: &str) {
    let at = h.get_by_label(name).rect().center();
    super::super::click(h, at);
    h.run_steps(3);
}

fn key(h: &mut H, key: Key) {
    h.key_press(key);
    h.run_steps(3);
}

fn types(h: &mut H, words: &str) {
    h.event(egui::Event::Text(words.into()));
    h.run_steps(2);
}

fn focused(h: &H) -> String {
    let on = h.root().children_recursive().find(|n| n.is_focused());
    on.and_then(|n| n.accesskit_node().label())
        .unwrap_or_default()
}

fn asked(h: &mut H) -> Vec<FormAsk> {
    std::mem::take(&mut h.state_mut().asked)
}

/// Where the card says it is, and the arrows that are off.
fn place(h: &H) -> (String, [bool; 2]) {
    let place = drawn(h).into_iter().find(|t| t.contains(" of "));
    let off = |name| h.get_by_label(name).accesskit_node().is_disabled();
    (
        place.unwrap_or_default().replace('\u{a0}', " "),
        ["Previous note", "Next note"].map(off),
    )
}

/// The arrows, and N and P, go through the notes of its kind in time, without one another stands
/// for; those of no kind are a kind of their own. With the list of notes open they go through that.
#[test]
fn a_notes_arrows_go_through_those_of_its_kind() {
    let mut h = noted(egui::vec2(1000.0, 1100.0));
    choose(&mut h, 2);
    assert_eq!(place(&h), ("2 of 3".into(), [false, false]));
    press(&mut h, "Next note");
    assert_eq!(heading(&h), "Last");
    assert_eq!(place(&h), ("3 of 3".into(), [false, true]));
    press(&mut h, "Previous note");
    key(&mut h, Key::P);
    assert_eq!(heading(&h), "In it");
    choose(&mut h, 0);
    assert_eq!(place(&h), ("1 of 2".into(), [true, false]));
    key(&mut h, Key::N);
    assert_eq!(heading(&h), "Between");
    h.state_mut().shelf.open(Some(List::Notes));
    h.run_steps(3);
    assert_eq!(place(&h), ("5 of 6".into(), [false, false]));
    press(&mut h, "Previous note");
    assert_eq!(heading(&h), "Stood for");
}

/// The small traces beside the rows, from the first, each from its own corner.
fn traces(h: &H) -> Vec<Vec<egui::Pos2>> {
    let shapes = super::super::flat(&h.output().shapes);
    let mut rows: Vec<_> = h.query_all_by_role(Role::ListBoxOption).collect();
    rows.sort_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    let trace = |at: egui::Rect| {
        (shapes.iter())
            .filter(|s| at.contains_rect(s.clip_rect) && s.clip_rect.height() > 4.0)
            .filter_map(|s| match &s.shape {
                egui::Shape::Mesh(m) => Some((s.clip_rect.min, m)),
                _ => None,
            })
            .flat_map(|(from, m)| m.vertices.iter().map(move |v| (v.pos - from).to_pos2()))
            .map(|p| egui::pos2((p.x * 8.0).round(), (p.y * 8.0).round()))
            .collect()
    };
    rows.into_iter().map(|row| trace(row.rect())).collect()
}

/// As much of the recording around each as around decoded items that last as long.
#[test]
fn the_notes_small_traces_reach_as_far_as_the_notes_are_long() {
    let mut h = noted(egui::vec2(1000.0, 1100.0));
    let transfers = items("swd")
        .into_iter()
        .filter(|i| i.id.kind == swd::TRANSFER);
    h.state_mut().rows = (transfers.take(100))
        .map(|i| Note {
            words: "One".into(),
            at: Some(i.start..i.end.unwrap()),
            ..Note::default()
        })
        .collect();
    let read = |h: &mut H| {
        let t = Instant::now();
        loop {
            h.step();
            let all = traces(h);
            if all.len() > 5 && all[..5].iter().all(|t| t.len() > 8) {
                return all[..5].to_vec();
            }
            assert!(t.elapsed() < Duration::from_secs(20), "{all:?}");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    h.state_mut().shelf.open(Some(List::Notes));
    let notes = read(&mut h);
    h.get_by_label("Channel: SWCLK");
    h.state_mut().shelf.open(Some(List::Decoder("swd".into())));
    read(&mut h);
    h.get_by_label("Channel: SWDIO").click();
    h.run_steps(2);
    h.get_all_by_label("SWCLK").last().unwrap().click();
    h.run_steps(3);
    h.get_by_label("Channel: SWCLK");
    assert_eq!(notes, read(&mut h));
}

/// Its words, its figure and what else there is to know of it, and what the reader can do with it:
/// one a program wrote is written about, not changed, and an agent's can go.
#[test]
fn a_notes_card_says_it_all_and_offers_what_can_be_done() {
    let mut h = noted(egui::vec2(1000.0, 1100.0));
    h.state_mut().by = vec![(0, By::Agent), (5, By::Program)];
    choose(&mut h, 2);
    let said = drawn(&h).join("|");
    for words in ["SWCLK 4 MHz", "Why it matters", "note-2"] {
        assert!(said.contains(words), "{words} in {said}");
    }
    assert!(h.query_by_label("Note").is_none());
    press(&mut h, "Change the note");
    press(&mut h, "Remove the note");
    choose(&mut h, 5);
    assert!(h.query_by_label("Change the note").is_none());
    assert!(h.query_by_label("Remove the note").is_none());
    press(&mut h, "Note");
    let mut writes = vec![Writes::Change, Writes::Remove, Writes::AboutNote];
    assert_eq!(h.state().writes, writes);
    choose(&mut h, 0);
    assert!(h.query_by_label("Change the note").is_none());
    press(&mut h, "Note");
    press(&mut h, "Remove the note");
    writes.extend([Writes::AboutNote, Writes::Remove]);
    assert_eq!(h.state().writes, writes);
    // As a question whether to remove it was answered with no.
    choose(&mut h, 2);
    h.state_mut().shelf.focus_remove();
    h.run_steps(3);
    assert_eq!(focused(&h), "Remove the note");
}

/// The list of the wires a note may measure opens on the one it measures: Enter alone takes that.
#[test]
fn the_wires_a_note_may_measure_open_on_its_own() {
    let mut h = noted(egui::vec2(1000.0, 1100.0));
    begin(&mut h);
    press(&mut h, "More");
    let of = |h: &H, name| h.query_by_role_and_label(Role::Button, name).is_some();
    assert!(of(&h, "SWCLK") && !of(&h, "SWDIO"));
    for keys in [&[Key::ArrowDown, Key::Enter][..], &[Key::Enter]] {
        let now = ["SWCLK", "SWDIO"].into_iter().find(|name| of(&h, name));
        let button = h.get_by_role_and_label(Role::Button, now.unwrap());
        button.click();
        h.run_steps(3);
        for &k in keys {
            key(&mut h, k);
        }
        assert!(of(&h, "SWDIO") && !of(&h, "SWCLK"), "{keys:?}");
    }
}

/// The fields of the form called `name`, down the form.
fn fields(h: &H, name: &str) -> Vec<(egui::Rect, String, bool)> {
    let field = |n: egui_kittest::Node<'_>| {
        let node = n.accesskit_node();
        (n.rect(), node.value().unwrap_or_default(), n.is_focused())
    };
    let mut fields: Vec<_> = h.get_all_by_label(name).map(field).collect();
    fields.sort_by(|a, b| a.0.top().total_cmp(&b.0.top()));
    fields
}

/// Types `words` in the field called `name` of the form's figure `k`, in place of what it holds.
fn figure(h: &mut H, name: &str, k: usize, words: &str) {
    let at = fields(h, name)[k].0.center();
    super::super::click(h, at);
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    types(h, words);
}

const FIGURE: &str = "The figure's name";
const IS: &str = "What it is";

/// A line for each figure of its own, and one that is empty for the next. What can't be is said at its
/// field, which has the focus, though the reader had put it away: a name there twice as the note is
/// added, and what the file refuses once it says so.
#[test]
fn a_notes_own_figures_are_a_line_each() {
    let mut h = noted(egui::vec2(1000.0, 1300.0));
    begin(&mut h);
    types(&mut h, "It answers");
    press(&mut h, "More");
    let names = |h: &H| -> Vec<String> { fields(h, FIGURE).into_iter().map(|f| f.1).collect() };
    let focus = |h: &H, name: &str| fields(h, name).iter().position(|f| f.2);
    let says = |h: &H, words: &str| drawn(h).iter().any(|t| t == words);
    assert_eq!(names(&h), [""]);
    figure(&mut h, FIGURE, 0, "asked");
    assert_eq!(names(&h), ["asked", ""]);
    figure(&mut h, IS, 0, "50 MHz");
    figure(&mut h, FIGURE, 1, "asked");
    figure(&mut h, IS, 1, "17");
    press(&mut h, "More");
    press(&mut h, "Add the note");
    assert_eq!(asked(&mut h), []);
    assert_eq!(focus(&h, FIGURE), Some(1));
    assert!(says(&h, "asked is there already"));
    types(&mut h, "_2");
    assert!(!says(&h, "asked is there already"));
    key(&mut h, Key::Enter);
    assert_eq!(asked(&mut h), [FormAsk::Put]);
    let values = |h: &H| h.state().form.as_ref().unwrap().note().values;
    let now = [("asked", "50 MHz"), ("asked_2", "17")].map(|(n, i)| (n.into(), i.into()));
    assert_eq!(values(&h), now.into());

    let why = "asked = \"50 MHz\" is not as this test has it";
    let refused = format!("annotation 1: values: {why}\nThe id is taken");
    h.state_mut().form.as_mut().unwrap().refused(refused);
    h.run_steps(3);
    assert_eq!(focus(&h, IS), Some(0));
    assert!(says(&h, why) && says(&h, "The id is taken"));

    // The next one's name has the focus once one is gone.
    let out = h.get_all_by_label("Take the figure out").map(|n| n.rect());
    let out = out.min_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    super::super::click(&mut h, out.center());
    h.run_steps(3);
    assert_eq!(names(&h), ["asked_2", ""]);
    assert_eq!(focus(&h, FIGURE), Some(0));
    assert_eq!(values(&h), [("asked_2".into(), "17".into())].into());
}

/// One that the reader adds takes the place of the role pressed before, by a name that none there has
/// and a look, and goes again as its chip is pressed or another's is.
#[test]
fn a_role_the_reader_adds_drives_the_wires() {
    let mut h = noted(egui::vec2(1000.0, 1300.0));
    let role = |name: &str, label: &str| escapement_tickwave_format::annotations::Role {
        name: name.into(),
        label: label.into(),
        colour: None,
        weight: 0.0,
        dash: None,
    };
    let there = [role("probe", "Probe drives")];
    let channels = h.state().viewer.recording(|r| r.channels().to_vec());
    let note = Written {
        start: Some(0),
        label: "It answers".into(),
        paint: Some("probe".into()),
        ..Written::default()
    };
    h.state_mut().form = Some(NoteForm::change(note, None, &channels).adds_roles(&there));
    h.run_steps(3);
    let now = |h: &H| h.state().form.as_ref().unwrap().note();
    let says = |h: &H, words: &str| drawn(h).iter().any(|t| t == words);
    let who = |h: &H| h.query_by_label("Who it is").is_some();
    assert!(!who(&h));
    press(&mut h, "name one");
    assert_eq!(focused(&h), "Who it is");
    assert_eq!(now(&h).paint, None);
    for (typed, why) in [
        ("", "Say who it is"),
        ("probe DRIVES", "Probe drives is there already"),
    ] {
        types(&mut h, typed);
        press(&mut h, "Change the note");
        assert_eq!(asked(&mut h), [], "{why}");
        assert!(says(&h, why), "{why}");
        assert_eq!(focused(&h), "Who it is");
    }
    h.key_press_modifiers(Modifiers::COMMAND, Key::A);
    types(&mut h, " Bootloader ");
    assert!(!says(&h, "Probe drives is there already"));
    press(&mut h, "blue, dashed 6 3");
    press(&mut h, "Change the note");
    assert_eq!(asked(&mut h), [FormAsk::Put]);
    let added = now(&h).role.expect("a role");
    assert_eq!(added.label, "Bootloader");
    assert_eq!(added.colour.day, "#2a78d6");
    assert_eq!(added.dash, Some(vec![6.0, 3.0]));

    press(&mut h, "name one");
    assert!(!who(&h));
    let had = now(&h);
    assert_eq!((had.paint.as_deref(), had.role), (Some("probe"), None));
    press(&mut h, "name one");
    // The recording has no role of that name to say what it is called.
    press(&mut h, "probe");
    assert!(!who(&h));
    let had = now(&h);
    assert_eq!((had.paint.as_deref(), had.role), (Some("probe"), None));
}

/// Enter has it added, in a field of several lines with Ctrl. One with nothing in it isn't: that,
/// or what the host says is wrong, stands on the card until the reader writes on, in the first field.
#[test]
fn a_note_is_written_with_the_keys() {
    let mut h = noted(egui::vec2(1000.0, 1100.0));
    begin(&mut h);
    assert_eq!(heading(&h), "A new note");
    assert_eq!(focused(&h), "What happens here");
    const FIRST: &str = "Write what happens here first";
    let says = |h: &H, words: &str| drawn(h).iter().any(|t| t == words);
    press(&mut h, "Add the note");
    assert_eq!(asked(&mut h), []);
    assert!(says(&h, FIRST));
    assert_eq!(focused(&h), "What happens here");
    types(&mut h, "It answers");
    assert!(!says(&h, FIRST));
    key(&mut h, Key::Enter);
    assert_eq!(asked(&mut h), [FormAsk::Put]);
    h.state_mut().form.as_mut().unwrap().put();
    h.run_steps(2);
    let off = h.get_by_label("Add the note").accesskit_node();
    assert!(off.is_disabled(), "once is enough");
    let form = h.state_mut().form.as_mut().unwrap();
    form.refused("There is one of that id".into());
    h.run_steps(3);
    assert!(says(&h, "There is one of that id"));
    assert_eq!(focused(&h), "What happens here");

    h.get_by_label("More, if it needs more").focus();
    h.run_steps(2);
    types(&mut h, "at once");
    assert!(!says(&h, "There is one of that id"));
    key(&mut h, Key::Enter);
    assert_eq!(asked(&mut h), []);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Enter);
    h.run_steps(3);
    assert_eq!(asked(&mut h), [FormAsk::Put]);
    let note = h.state().form.as_ref().unwrap().note();
    assert_eq!((&*note.label, &*note.text), ("It answers", "at once"));
    press(&mut h, "Cancel");
    assert_eq!(asked(&mut h), [FormAsk::Drop]);
}

/// Beside a list the card's left part is at its narrowest, and what the form has there stays in it.
#[test]
fn the_forms_buttons_keep_clear_of_its_fields() {
    let mut h = noted(egui::vec2(1400.0, 900.0));
    // As wide as a host's font may have them.
    (h.ctx).all_styles_mut(|style| style.spacing.button_padding.x = 20.0);
    h.state_mut().shelf.open(Some(List::Notes));
    begin(&mut h);
    let channels = h.state().viewer.recording(|r| r.channels().to_vec());
    let note = h.state().form.as_ref().unwrap().note();
    for (form, words) in [
        (NoteForm::new(note.clone(), None, &channels), "Add the note"),
        (NoteForm::change(note, None, &channels), "Change the note"),
    ] {
        h.state_mut().form = Some(form);
        h.run_steps(3);
        let [puts, cancel, field] =
            [words, "Cancel", "What happens here"].map(|name| h.get_by_label(name).rect());
        assert!(field.left() > puts.left(), "side by side");
        for button in [puts, cancel] {
            assert!(
                button.right() < field.left(),
                "{words}: {button:?} {field:?}"
            );
        }
        assert!(!puts.intersects(cancel), "{words}");
    }
}

/// Escape says so from the form, a field of it scrolled out of sight too, from the plot, and after a
/// press on a button, which has no focus. The reader who writes on has it where it was.
#[test]
fn escape_leaves_the_form_from_wherever_the_focus_is() {
    let mut h = noted(egui::vec2(700.0, 400.0));
    begin(&mut h);
    press(&mut h, "More");
    h.get_by_label("id, for a link to it").focus();
    h.run_steps(3);
    let resumes = |h: &mut H| {
        assert_eq!(asked(h), [FormAsk::Leave]);
        h.state_mut().form.as_mut().unwrap().resume();
        h.run_steps(3);
        focused(h)
    };
    key(&mut h, Key::Escape);
    assert_eq!(resumes(&mut h), "id, for a link to it");
    press(&mut h, "all");
    assert_eq!(focused(&h), "");
    key(&mut h, Key::Escape);
    assert_eq!(resumes(&mut h), "id, for a link to it");
    let over = h.get_by_label("id, for a link to it").rect().center();
    super::super::wheel(&mut h, over, egui::vec2(0.0, 2_000.0), Modifiers::NONE);
    let shelf = h.state().shelf.room(h.ctx.content_rect().shrink(8.0)).shelf;
    let field = h.query_by_label("id, for a link to it").map(|n| n.rect());
    assert!(
        field.is_none_or(|at| !shelf.intersects(at)),
        "{field:?} in {shelf:?}"
    );
    key(&mut h, Key::Escape);
    assert_eq!(resumes(&mut h), "id, for a link to it");
    h.get_by_label_contains("Plot.").focus();
    h.run_steps(2);
    key(&mut h, Key::Escape);
    assert_eq!(asked(&mut h), [FormAsk::Leave]);
}

/// What the reader went to instead comes once the host has let go of the note, or never, where they
/// write on. N goes nowhere.
#[test]
fn what_takes_the_card_waits_for_the_note() {
    let mut h = noted(egui::vec2(1000.0, 1100.0));
    h.state_mut().shelf.open(Some(List::Notes));
    choose(&mut h, 2);
    let row = |h: &mut H, words: &str| {
        let row = h.get(by().role(Role::ListBoxOption).label_contains(words));
        let at = row.rect().center();
        super::super::click(h, at);
        h.run_steps(3);
    };
    begin(&mut h);
    types(&mut h, "Unfinished");
    h.get_by_label_contains("Plot.").focus();
    h.run_steps(2);
    key(&mut h, Key::N);
    assert_eq!(asked(&mut h), []);
    row(&mut h, "Last");
    assert_eq!(asked(&mut h), [FormAsk::Leave]);
    assert_eq!(
        (heading(&h), h.state().chosen),
        ("A new note".into(), Some(2))
    );
    h.state_mut().shelf.stay();
    h.state_mut().form = None;
    h.run_steps(3);
    assert_eq!(heading(&h), "The access");

    begin(&mut h);
    row(&mut h, "Last");
    h.state_mut().form = None;
    h.run_steps(3);
    assert_eq!(heading(&h), "Last");
}

/// An item's card has the note that names it before one that only lies in it, each with what it
/// measures: after its words, or under them where that has no room.
#[test]
fn an_items_card_has_what_the_notes_on_it_measure() {
    for (wide, beside) in [(1000.0, true), (360.0, false)] {
        let mut h = noted(egui::vec2(wide, 1100.0));
        let item = (items("swd").into_iter())
            .find(|i| i.id.kind == swd::TRANSFER)
            .unwrap();
        let mean = "SWCLK 999.93 kHz mean of 45 periods, as long as it lasts";
        h.state_mut().figures = vec![(2, mean.into())];
        h.state_mut().decoded.chosen.selected = Some((0, item.id));
        h.state_mut().shelf.show_item();
        until(&mut h, "the item", |v| {
            v.decode.selected(&v.decoded).is_some()
        });
        h.run_steps(5);
        let [name, other] = ["The access", "In it"].map(|n| {
            let node = h.get(by().role(Role::Button).label(n));
            node.rect()
        });
        assert!(name.top() < other.top(), "{wide}");
        let texts = super::super::flat(&h.output().shapes);
        let figure = (texts.iter()).find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == mean => {
                Some(t.galley.rect.translate(t.pos.to_vec2()))
            }
            _ => None,
        });
        let figure = figure.expect("what it measures");
        let is_beside = figure.left() > name.right() && figure.y_range().contains(name.center().y);
        let is_under = figure.top() >= name.bottom() - 1.0 && figure.bottom() <= other.top() + 1.0;
        assert_eq!((is_beside, is_under), (beside, !beside), "{wide}");
    }
}
