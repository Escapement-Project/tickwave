//! A row that says its items' text (`KindDecl::text_in_row`) where they are too narrow to read apart: a
//! box for each stretch of it that `present::said_in_row` gives, with the stretch's words. The items
//! stay the ones that answer to the pointer, and what is said of one alone is drawn at its place.

use std::collections::BTreeMap;

use super::*;
use crate::cells::cut;

/// An item where its row draws it: its box, whether the window shows its end, and whether an error by
/// itself has its foot over the box (`Track::laid_over`).
pub(super) struct Placed<'s> {
    pub r: Rect,
    pub item: &'s Item,
    pub ends: bool,
    pub footed: bool,
}

impl Track<'_> {
    /// The rows that say the text of their items in `meeting` (`present::rows_said`).
    pub(super) fn text_rows(&self, ui: &Ui, s: &Scale, meeting: &[(Id, &Item)]) -> Vec<usize> {
        let wide = |item: &Item| {
            let (start, end) = self.ticks(item);
            (end - start) / s.per
        };
        let items = meeting.iter().map(|(_, item)| (item.id.kind, wide(item)));
        present::rows_said(self.schema, items, || {
            let (labels, ink) = (self.palette.labels.clone(), self.palette.ink);
            let letter = (ui.painter()).layout_no_wrap(present::SAID_WIDEST.into(), labels, ink);
            f64::from(letter.size().x + 2.0 * PAD)
        })
    }

    /// `placed`, a lane's items in order: a box for each stretch of their text, and those in none as any
    /// item is drawn.
    pub(super) fn text_row(
        &self,
        ui: &Ui,
        s: &Scale,
        least: &Least<'_>,
        (placed, store): (&[Placed<'_>], &BTreeMap<Id, Item>),
        shapes: &mut Vec<Shape>,
    ) {
        let ticked = |at: &Placed<'_>| self.ticks(at.item);
        let row: Vec<_> = (placed
            .iter()
            .map(|at| (at.item, ticked(at).0..ticked(at).1)))
        .collect();
        let said = present::said_in_row(self.schema, &row, present::SAID_APART * s.per);
        let mut said = said.into_iter().peekable();
        let left = |n: usize| placed.get(n).map_or(s.right, |at| at.r.left());
        let mut n = 0;
        while let Some(at) = placed.get(n) {
            if let Some(said) = said.next_if(|said| said.items.start == n) {
                n = said.items.end;
                self.stretch(ui, &placed[said.items], &said.text, left(n), shapes);
                continue;
            }
            n += 1;
            if !self.boxed(ui, least, at, store, shapes) {
                self.beside(ui, least, store, (at.r, at.item), left(n), shapes);
            }
        }
    }

    /// One box over the items `of`, which say `text`, the next on the lane starting at `next`: over it
    /// what each of them has of its own, and then the words.
    fn stretch(&self, ui: &Ui, of: &[Placed<'_>], text: &str, next: f32, shapes: &mut Vec<Shape>) {
        let (p, last) = (self.palette, &of[of.len() - 1]);
        let r = Rect::from_min_max(of[0].r.min, last.r.max);
        let mark = self.end_mark(last);
        shapes.push(outline(r, Stroke::new(1.0, p.ink_2), mark.is_some()));
        let taken = mark.map_or(0.0, |mark| self.marked(ui, r, mark, shapes));
        for at in of {
            let stroke = self.stroke(at.item);
            // Not its sides, which would cut through the words, nor the box's round corners.
            let x = at.r.x_range().intersection(r.x_range().shrink(CORNER));
            if condition(at.item) && x.span() > 0.0 {
                let edges = [r.top(), r.bottom() - 1.0].map(|y| y..=y + 1.0);
                shapes.extend(edges.map(|y| {
                    let edge = Rect::from_x_y_ranges(x, y);
                    Shape::rect_filled(edge, 0.0, p.attention_ink)
                }));
            }
            if self.selected == Some(at.item.id) {
                shapes.push(outline(at.r, stroke, self.end_mark(at).is_some()));
            }
            if self.is_wrong(at.item) {
                shapes.push(self.foot(at.r, stroke));
            }
        }
        if r.height() < p.labels.size {
            return;
        }
        let inside = r.width() - 2.0 * PAD - taken;
        let beside = next - PAD - (r.right() + PAD);
        if let Some((words, out)) = self.text_words(ui, text, (inside, beside)) {
            let (x, ink) = match out {
                true => (r.right() + PAD, p.ink_2),
                false => (r.left() + PAD, p.ink),
            };
            let at = pos2(x, r.center().y - words.size().y / 2.0);
            shapes.push(Shape::galley(at, words, ink));
        }
    }

    /// `text` whole where a stretch's box has room for it, `inside`, or the row `beside` the box, and
    /// else cut to the box; and whether it stands beside. None where the box holds no letter of it.
    fn text_words(
        &self,
        ui: &Ui,
        text: &str,
        (inside, beside): (f32, f32),
    ) -> Option<(std::sync::Arc<egui::Galley>, bool)> {
        let (p, labels) = (self.palette, &self.palette.labels);
        let out = past(ui, labels, text, inside).is_some();
        let (room, ink) = match out {
            true => (beside, p.ink_2),
            false => (inside, p.ink),
        };
        if past(ui, labels, text, room).is_none() {
            let whole = (ui.painter()).layout_no_wrap(text.to_owned(), labels.clone(), ink);
            if whole.size().x <= room {
                return Some((whole, out));
            }
        }
        let least: String = text.chars().take(1).chain(['…']).collect();
        if past(ui, labels, &least, inside).is_some() {
            return None;
        }
        // Somewhat more than fits, for a font may set two letters closer than each alone.
        let end = past(ui, labels, text, 1.25 * inside).unwrap_or(text.len());
        Some((
            cut(ui.painter(), &text[..end], labels, p.ink, inside).0,
            false,
        ))
    }
}

/// The end of the first letter of `text` that `room` doesn't hold, by how wide `font` has each: a line
/// can be far longer than what shows of it, and laying it out would shape it all.
fn past(ui: &Ui, font: &egui::FontId, text: &str, room: f32) -> Option<usize> {
    ui.fonts_mut(|f| {
        let mut wide = 0.0;
        let mut letters = text.char_indices();
        let (at, letter) = letters.find(|&(_, letter)| {
            wide += f.glyph_width(font, letter);
            wide > room
        })?;
        Some(at + letter.len_utf8())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::tests::fills;
    use egui::{Color32, Event, FontId, PointerButton, Pos2};
    use escapement_tickwave_decode::{Cause, Field, Status, Value};
    use escapement_tickwave_decoders::uart::{self, BYTE, CHAR, DATA, FRAMING};
    use present::wrong::{Wrong, wrong};
    use std::ops::Range;

    /// Fine enough that no place a test asks for is rounded away.
    const TICKS_A_POINT: f32 = 100.0;
    const PLOT: f32 = 600.0;

    fn tick(x: f32) -> Tick {
        (x * TICKS_A_POINT).round() as Tick
    }

    fn item(kind: KindId, x: Rangef) -> Item {
        let mut item = Item::new(Id::new(kind, tick(x.min)), tick(x.min));
        (item.end, item.status) = (Some(tick(x.max)), Some(Status::Complete));
        item
    }

    /// A UART's bytes that send `text` back to back from `x` on, each `wide` points.
    fn sent(text: &str, x: f32, wide: f32) -> Vec<Item> {
        let starts = (0..).map(|n| x + n as f32 * wide);
        (text.bytes().zip(starts))
            .map(|(byte, x)| {
                let mut item = item(BYTE, Rangef::new(x, x + wide));
                let (value, bits) = (byte.into(), 8);
                item.fields = vec![
                    Field::new(DATA, Value::Word { value, bits }),
                    Field::new(CHAR, Value::Text(char::from(byte).into())),
                ];
                item
            })
            .collect()
    }

    /// What a row draws: its outlines, its fills and its words.
    #[derive(Debug, Default)]
    struct Drawn {
        boxes: Vec<(Rect, Stroke)>,
        fills: Vec<(Rect, Color32)>,
        words: Vec<(String, Rect)>,
        clicked: Option<Id>,
    }

    impl Drawn {
        fn says(&self) -> Vec<&str> {
            self.words.iter().map(|(words, _)| words.as_str()).collect()
        }

        /// The outlines in `stroke`, left to right.
        fn across(&self, stroke: Stroke) -> Vec<(f32, f32)> {
            let of = self.boxes.iter().filter(|(_, s)| *s == stroke);
            of.map(|(r, _)| (r.left(), r.right())).collect()
        }
    }

    /// Items over a window of `PLOT` points.
    struct Row {
        schema: Schema,
        items: BTreeMap<Id, Item>,
        wrong: Wrong,
        palette: Palette,
        selected: Option<Id>,
        /// Where the window starts, in points.
        from: f32,
    }

    impl Row {
        fn of(schema: Schema, items: impl IntoIterator<Item = Item>) -> Self {
            let items = items.into_iter().map(|i| (i.id, i)).collect();
            let mut palette = Palette::from_visuals(&egui::Visuals::light());
            // Its letters differ in width.
            palette.labels = FontId::proportional(14.0);
            let is_error = |i: &Item| schema.kind(i.id.kind).is_some_and(|kind| kind.error);
            Self {
                wrong: wrong(&schema, &items, schema.lead, is_error),
                schema,
                items,
                palette,
                selected: None,
                from: 0.0,
            }
        }

        fn sending(items: impl IntoIterator<Item = Item>) -> Self {
            Self::of(uart::schema(), items)
        }

        fn from(self, from: f32) -> Self {
            Self { from, ..self }
        }

        /// What it draws in the rows at `lanes`, after a click at `click`.
        fn drawn(&self, lanes: Range<usize>, click: Option<Pos2>) -> Drawn {
            let map = Mapping::IDENTITY;
            let density = Density::of(&self.schema, &self.items, &map, condition);
            let window = tick(self.from)..tick(self.from + PLOT);
            let shown = Shown::new(window, 0.0..PLOT);
            let labels = Labels::default();
            let ctx = egui::Context::default();
            let mut drawn = Drawn::default();
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            let frames = click.map_or(vec![vec![]], |at| {
                let pressed = [true, false].map(|on| vec![button(at, on)]);
                [vec![Event::PointerMoved(at)]]
                    .into_iter()
                    .chain(pressed)
                    .collect()
            });
            for events in frames {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(PLOT, 400.0))),
                    events,
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| {
                    let (schema, items) = (&self.schema, &self.items);
                    let (density, labels, p) = (&density, &labels, &self.palette);
                    let track = Track::new(&shown, "", schema, items, density, labels, p, map);
                    let r = ui.add(track.wrong(Some(&self.wrong)).selected(self.selected));
                    drawn.clicked = drawn.clicked.or(Track::clicked(&r));
                });
                out.textures_delta.clear();
                (drawn.boxes, drawn.fills, drawn.words) = Default::default();
                let on = |y: f32| lanes.contains(&((y / ROW) as usize));
                for shape in out.shapes.into_iter().map(|c| c.shape) {
                    let filled = fills(&shape).into_iter();
                    drawn.fills.extend(filled.filter(|(r, _)| on(r.top())));
                    match shape {
                        Shape::Rect(r) if !r.stroke.is_empty() && on(r.rect.top()) => {
                            drawn.boxes.push((r.rect, r.stroke));
                        }
                        Shape::Text(t) if t.pos.x > 0.0 && on(t.pos.y) => {
                            let glyphs = t.galley.rows[0].glyphs.iter();
                            let at = Rect::from_min_size(t.pos, t.galley.size());
                            drawn.words.push((glyphs.map(|g| g.chr).collect(), at));
                        }
                        _ => {}
                    }
                }
            }
            drawn
        }

        /// What the bytes' row draws.
        fn bytes(&self) -> Drawn {
            self.drawn(1..2, None)
        }

        /// How wide a byte is that has just the room for `words`.
        fn holding(&self, words: &str) -> f32 {
            let mut wide = 0.0;
            let mut out = egui::Context::default().run_ui(Default::default(), |ui| {
                let labels = self.palette.labels.clone();
                let words = (ui.painter()).layout_no_wrap(words.into(), labels, Color32::BLACK);
                wide = words.size().x + 2.0 * PAD;
            });
            out.textures_delta.clear();
            wide
        }

        fn box_ink(&self) -> Stroke {
            Stroke::new(1.0, self.palette.ink_2)
        }
    }

    /// Bytes with less room than a "W" needs say their lines, and wider ones their letters, whether a
    /// "W" is in sight or only letters that would fit.
    #[test]
    fn the_zoom_alone_says_whether_a_row_says_letters_or_lines() {
        let least = Row::sending([]).holding("W");
        let text = format!("{}W", "i".repeat(40));
        for (wide, lines) in [(least - 0.5, true), (least + 0.5, false)] {
            for (first, sees) in [(0.0, false), (15.0, true)] {
                let row = Row::sending(sent(&text, 0.0, wide)).from(first * wide);
                let drawn = row.bytes();
                assert_eq!(drawn.says().concat().contains('W'), sees);
                let one = drawn.words.len() == 1 && drawn.boxes.len() == 1;
                assert_eq!(one, lines, "{wide} wide: {:?}", drawn.says());
            }
        }
    }

    /// A silence of 24 points parts a line, and one of 23 doesn't.
    #[test]
    fn a_silence_in_sight_parts_the_text() {
        let says = |gap: f32| {
            let after = 40.0 + gap;
            let items = [sent("hey ", 0.0, 10.0), sent("you", after, 10.0)].concat();
            let row = Row::sending(items);
            let drawn = row.bytes();
            let says = drawn.says().iter().map(ToString::to_string).collect();
            (drawn.across(row.box_ink()), says)
        };
        let one: (Vec<_>, Vec<String>) = (vec![(0.0, 93.0)], vec!["hey you".into()]);
        assert_eq!(says(23.0), one);
        let two = (
            vec![(0.0, 40.0), (64.0, 94.0)],
            vec!["hey ".into(), "you".into()],
        );
        assert_eq!(says(24.0), two);
    }

    /// The text starts at the window's left edge, with the byte that is cut off there, and not with one
    /// that ends there.
    #[test]
    fn the_text_begins_with_the_first_byte_in_sight() {
        for (from, says) in [(0.0, "abcdef"), (25.0, "cdef"), (30.0, "def")] {
            let row = Row::sending(sent("abcdef", 0.0, 10.0)).from(from);
            let drawn = row.bytes();
            assert_eq!(drawn.says(), [says]);
            assert_eq!(drawn.words[0].1.left(), PAD);
            assert_eq!(drawn.across(row.box_ink()), [(0.0, 60.0 - from)]);
        }
    }

    /// Words too long for their box stand beside it where the next box leaves them the room, else they
    /// are cut, and a box with no room for a letter and the "…" is empty.
    #[test]
    fn words_too_long_for_their_box_stand_beside_it_or_are_cut() {
        let after = |wide: f32, next: f32| {
            let next = 8.0 * wide + next;
            let items = [sent("MMMMMMMM", 0.0, wide), sent(" ", next, wide)].concat();
            Row::sending(items).bytes()
        };
        let room = Row::sending([]).holding("MMMMMMMM");
        let beside = after(5.0, room);
        assert_eq!(beside.says(), ["MMMMMMMM", " "]);
        assert_eq!(beside.words[0].1.left(), 40.0 + PAD);
        let cut = after(5.0, room - 1.0);
        assert_eq!(cut.says()[0], "M…");
        let at = cut.words[0].1;
        assert!(at.left() == PAD && at.right() <= 40.0 - PAD, "{at:?}");
        assert_eq!(after(3.0, room - 1.0).says(), [" "]);
    }

    /// The byte under the pointer is washed and is the one a click selects, though one box is drawn
    /// for them all.
    #[test]
    fn the_pointer_and_a_click_find_the_byte() {
        let row = Row::sending(sent("abcdef", 0.0, 10.0));
        let drawn = row.drawn(1..2, Some(pos2(33.0, 1.5 * ROW)));
        let washed: Vec<_> = (drawn.fills.iter())
            .filter(|(_, fill)| *fill == row.palette.wash)
            .map(|(r, _)| (r.left(), r.right()))
            .collect();
        assert_eq!(washed, [(30.0, 40.0)]);
        assert_eq!(drawn.clicked, Some(Id::new(BYTE, tick(30.0))));
        assert_eq!(drawn.across(row.box_ink()), [(0.0, 60.0)]);
    }

    /// Over the box, a byte with an error has the red foot over its own width, one with a value it can't
    /// know the box's top and bottom edges in the attention ink, and the selected one its own outline.
    #[test]
    fn what_is_said_of_one_byte_is_at_its_place() {
        let mut bytes = sent("abcdef", 0.0, 10.0);
        let mut error = item(FRAMING, Rangef::new(10.0, 20.0));
        error.parent = Some(bytes[1].id);
        bytes[3].status = Some(Status::Incomplete(Cause(0)));
        let selected = bytes[5].id;
        bytes.push(error);
        let mut row = Row::sending(bytes);
        row.selected = Some(selected);
        let (drawn, p) = (row.bytes(), &row.palette);
        assert_eq!(drawn.says(), ["abcdef"]);
        assert_eq!(drawn.across(row.box_ink()), [(0.0, 60.0)]);
        assert_eq!(drawn.across(Stroke::new(2.0, p.ink)), [(50.0, 60.0)]);
        assert_eq!(drawn.boxes.len(), 2);
        let filled = |ink: Color32| -> Vec<Rect> {
            let of = drawn.fills.iter().filter(|(_, fill)| *fill == ink);
            of.map(|(r, _)| *r).collect()
        };
        let [red] = filled(p.fault_fill)[..] else {
            panic!("{:?}", drawn.fills);
        };
        assert_eq!((red.left(), red.right()), (11.0, 19.0));
        let (y, x) = (drawn.boxes[0].0.y_range(), Rangef::new(30.0, 40.0));
        let edges = [y.min..=y.min + 1.0, y.max - 1.0..=y.max];
        let edges = edges.map(|y| Rect::from_x_y_ranges(x, y));
        assert_eq!(filled(p.attention_ink), edges);
    }

    /// An error that happened to no byte keeps its own box in the row, and parts the text.
    #[test]
    fn an_error_by_itself_stands_between_the_lines() {
        let alone = item(FRAMING, Rangef::new(30.0, 40.0));
        let items = [sent("abc", 0.0, 10.0), sent("def", 40.0, 10.0), vec![alone]].concat();
        let row = Row::sending(items);
        let drawn = row.bytes();
        let boxes = drawn.across(row.box_ink());
        assert_eq!(drawn.says(), ["abc", "def"]);
        assert_eq!(boxes, [(0.0, 30.0), (30.0, 40.0), (40.0, 70.0)]);
    }

    /// The bytes of every other decoder have a box each, however narrow.
    #[test]
    fn only_a_uarts_row_says_its_text() {
        let registry = escapement_tickwave_decoders::recipe::registry();
        let mut read = vec![];
        for decoder in &registry.decoders {
            let (name, schema) = (&decoder.definition().name, &decoder.definition().schema);
            let text = (0..)
                .zip(&schema.kinds)
                .find_map(|(k, kind)| Some((k, kind.text?)));
            let Some((kind, data)) = text else { continue };
            let mut items = sent("abcdef", 0.0, 10.0);
            for i in &mut items {
                i.id.kind = KindId(kind);
                i.fields.truncate(1);
                i.fields[0].field = data;
            }
            let row = Row::of(schema.clone(), items);
            let boxes = row.drawn(0..schema.layout().0, None).across(row.box_ink());
            read.extend((boxes.len() != 6).then_some(name.to_string()));
        }
        assert_eq!(read, ["uart"]);
    }
}
