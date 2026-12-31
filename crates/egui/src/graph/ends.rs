//! The two ends of all that is kept of a recording that isn't saved, at the ends of the strip over the
//! rows (`Graph::taking`, `Graph::overview`): a bar each to drag, with its time in a field to type
//! over. The strip shows what goes hatched.

use std::ops::Range;

use egui::accesskit::Invalid;
use egui::{Align2, CornerRadius, FontId, FontSelection, Frame as Around, Margin, Shape, TextEdit};
use escapement_tickwave_view::Drawn;
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::shape::{held_keep, key_step, snap};
use escapement_tickwave_view::time::{to_ticks, typed_time};
use escapement_tickwave_words::{of, tr};

use super::flags::{HOW, put_over, says_wrong, select_all};
use super::overview::Lies;
use super::shaping::{By, End, Keep, LastTrim, own_kind};
use super::*;

/// A bar's width, outside what is kept.
pub(super) const BAR: f32 = 10.0;
/// How far a bar reaches past the strip, over it and under it.
const PAST: f32 = 4.0;
/// The line over and under what is kept.
const LINE: f32 = 2.5;
/// A time's field: its height, what it is wider than the longest time by, how far inside what is kept
/// it stands from its bar, clear of the handle that the lens has there, and its figures' height.
const TALL: f32 = 22.0;
const AROUND: f32 = 16.0;
const APART: f32 = 12.0;
const FIGURES: f32 = 12.0;
/// How near an edge an end lands on it, in points of the strip.
const SNAP: f64 = 6.0;

/// The ends in a frame, and what they keep to the next.
#[derive(Clone, Debug, Default)]
pub(super) struct Ends {
    /// Whether each bar is lit, and whether it has the keys' focus.
    lit: [(bool, bool); 2],
    /// What a drag or a key changed.
    change: Option<ShapeChange>,
    drag: Option<Drag>,
    typing: Option<Typing>,
    /// The end under the pointer or with the focus in the last frame, and in this one: where the times
    /// have no room for both, its is the one that shows.
    used: Option<End>,
    uses: Option<End>,
}

#[derive(Clone, Debug)]
struct Drag {
    end: End,
    /// Where the press was across, and whether the pointer has moved from there.
    from: f32,
    moved: bool,
    stood: Stood,
}

/// How the channels stood before an end moved: where that was on the axis, and what each keeps.
#[derive(Clone, Debug)]
struct Stood {
    edge: i64,
    keeps: Vec<(usize, Keep)>,
}

/// The time typed for an end.
#[derive(Clone, Debug)]
struct Typing {
    end: End,
    text: String,
    /// The time it stands in for, which gives a number alone its unit.
    shown: String,
    wrong: Option<&'static str>,
}

/// What the channels taken keep on the axis, from the first of it to the last, and all they have.
#[derive(Clone, Debug)]
struct Span {
    kept: Range<i64>,
    all: Range<i64>,
}

impl Span {
    fn edge(&self, end: End) -> i64 {
        match end {
            End::Start => self.kept.start,
            End::End => self.kept.end,
        }
    }

    /// `tick` where `end` can stand: in what the channels have, and a tick from the other end.
    fn able(&self, end: End, tick: i64) -> i64 {
        let Self { kept, all } = self;
        match end {
            End::Start => tick.min(kept.end.saturating_sub(1)).max(all.start),
            End::End => tick.max(kept.start.saturating_add(1)).min(all.end),
        }
    }
}

const ENDS: [End; 2] = [End::Start, End::End];

/// What one channel keeps, `keep` on the axis, once the end `end` of all that is kept has gone from
/// `edge` to `to`: in, it is held to the end; out, a part that stood at the end goes with it, and
/// one cut shorter stays. testdata/view/capture-rows.json holds it.
fn end_moved(end: End, keep: Range<i64>, edge: i64, to: i64) -> Range<i64> {
    match end {
        End::Start if to >= edge => keep.start.max(to)..keep.end,
        End::Start if keep.start <= edge => keep.start.min(to)..keep.end,
        End::End if to <= edge => keep.start..keep.end.min(to),
        End::End if keep.end >= edge => keep.start..keep.end.max(to),
        _ => keep,
    }
}

/// Where the times' fields lie, `wide` each, beside bars at `a` and `b` in the strip `across`: outside
/// what is kept where there is room, else inside; and whether they have no room for both.
fn fields(across: egui::Rangef, a: f32, b: f32, wide: f32) -> ([f32; 2], bool) {
    let need = wide + BAR + 4.0;
    let out = [a - across.min >= need, across.max - b >= need];
    let inside = out.iter().filter(|out| !**out).count() as f32;
    let close = inside > 0.0 && b - a < inside * (wide + APART) + APART;
    let (before, after) = (a - need + 2.0, b + BAR + 2.0);
    let at = match out {
        // The one that shows would cover the other end's bar inside.
        [false, true] if close => [after, after],
        [true, false] if close => [before, before],
        [first, last] => [
            if first { before } else { a + APART },
            if last { after } else { b - APART - wide },
        ],
    };
    let most = (across.max - wide).max(across.min);
    (at.map(|x| x.clamp(across.min, most)), close)
}

impl Graph<'_> {
    /// How much room the bars take right of the plot, which the strip is as wide as.
    pub(super) fn bars_room(&self) -> f32 {
        match (&self.shape, self.taking) {
            (None, _) => 0.0,
            (_, None) => super::shaping::BAR,
            (_, Some(_)) => BAR + 2.0,
        }
    }

    /// How far left of the strip a host keeps off the bar at its start.
    pub(super) fn bar_clear(&self) -> f32 {
        self.taking.map_or(0.0, |_| BAR + 6.0)
    }

    /// The channels that hold data of their own, with where it lies.
    pub(super) fn own_spans(facts: &Facts) -> impl Iterator<Item = (usize, &Range<i64>)> {
        let spans = facts.spans.iter().flat_map(|s| s.iter()).enumerate();
        spans.filter_map(|(c, span)| {
            let own = facts.channels.get(c).is_some_and(|i| own_kind(&i.kind));
            span.as_ref().filter(|_| own).map(|span| (c, span))
        })
    }

    /// What is kept of the channels taken; None where none is taken, or before the viewer has read
    /// where their data lies.
    fn kept_span(&self, facts: &Facts) -> Option<Span> {
        let taking = self.taking?;
        let shape = self.shape.as_deref()?;
        let on = |c: usize, r: &Range<i64>| shape.onto(c, r.start)..shape.onto(c, r.end);
        let about = |a: Range<i64>, b: Range<i64>| a.start.min(b.start)..a.end.max(b.end);
        Self::own_spans(facts)
            .filter(|(c, _)| taking.channels.contains(c))
            .map(|(c, all)| {
                let kept = shape.keep(c).map_or_else(|| on(c, all), |k| on(c, &k));
                Span {
                    kept,
                    all: on(c, all),
                }
            })
            .reduce(|a, b| Span {
                kept: about(a.kept, b.kept),
                all: about(a.all, b.all),
            })
    }

    /// How the channels stand, `edge` where `end` is; or where the trim made last is that end's, how
    /// they stood before that, so that a run of keys is one.
    fn stood(&self, facts: &Facts, (end, edge): (End, i64), last: Option<&LastTrim>) -> Stood {
        if let Some((edge, keeps)) = last.and_then(|t| t.before_end(end)) {
            return Stood { edge, keeps };
        }
        let keep = |c| self.shape.as_deref().and_then(|s| s.keep(c));
        let keeps = Self::own_spans(facts).map(|(c, _)| (c, keep(c)));
        Stood {
            edge,
            keeps: keeps.collect(),
        }
    }

    /// Puts `end` at `to` from how the channels `stood`, those that aren't taken with the others.
    fn trim_end(
        &mut self,
        facts: &Facts,
        (end, to): (End, i64),
        stood: &Stood,
        memory: &mut Memory,
    ) -> Option<ShapeChange> {
        let shape = self.shape.as_deref_mut()?;
        let mut kept = Vec::new();
        let mut changed = false;
        for (c, span) in Self::own_spans(facts) {
            let was = stood.keeps.iter().find(|k| k.0 == c);
            let was = was.and_then(|k| k.1.clone());
            let own = was.as_ref().unwrap_or(span);
            let on = shape.onto(c, own.start)..shape.onto(c, own.end);
            let on = end_moved(end, on, stood.edge, to);
            let on = shape.back(c, on.start)..shape.back(c, on.end);
            let keep = held_keep(on, span.clone());
            changed |= shape.keep(c) != keep;
            shape.set_keep(c, keep.clone());
            kept.push((c, was, keep));
        }
        let trims = kept.iter().any(|(_, was, now)| was != now);
        let by = By::Kept(end, stood.edge);
        memory.last_trim = trims.then(|| LastTrim::new(by, kept, shape));
        changed.then_some(ShapeChange::TrimmedAll)
    }

    /// `tick`, or an edge of a channel taken within `reach` ticks of it, on the strip or in the plot.
    fn end_snapped(&self, frame: &Frame, tick: i64, reach: f64) -> i64 {
        let Some((held, taking)) = frame.held.zip(self.taking) else {
            return tick;
        };
        let asked = held.request.fallbacks.iter().zip(&held.answer.fallbacks);
        let small = asked.filter_map(|(&(c, _), over)| match &over.channel {
            Drawn::Digital {
                edges: Some(spans), ..
            } if taking.channels.contains(&c) => {
                let ticks = spans.iter().flat_map(|s| &s.ticks);
                Some(ticks.map(|&t| self.drawn_at(held, c, t)).collect())
            }
            _ => None,
        });
        let drawn = (taking.channels.iter()).filter_map(|&c| self.drawn_edges(held, c));
        let edges: Vec<Vec<i64>> = small.chain(drawn).collect();
        let edges: Vec<&[i64]> = edges.iter().map(Vec::as_slice).collect();
        let by = snap(&[&[tick]], &edges, 0, i64::MIN..i64::MAX, reach);
        tick.saturating_add(by.unwrap_or(0))
    }

    /// The bars at the strip's ends, over its own gestures: a drag, landing on an edge unless Alt is
    /// held, and their keys, for which a point is `per` ticks (`keys::KEPT`). Escape takes back the
    /// trim made last.
    pub(super) fn ends_input(
        &mut self,
        ui: &Ui,
        id: egui::Id,
        frame: &Frame,
        (lies, per): (Option<&Lies>, f64),
        memory: &mut Memory,
    ) {
        let Some((lies, span)) = lies.zip(self.kept_span(frame.facts)) else {
            let typing = memory.ends.typing.take();
            memory.ends = Ends {
                typing,
                ..Ends::default()
            };
            return;
        };
        let mut change = None;
        memory.ends.used = memory.ends.uses.take();
        let keyboard = keyboard::keyboard_last(ui.ctx());
        let mut dragged = false;
        for (k, end) in ENDS.into_iter().enumerate() {
            let edge = span.edge(end);
            let r = self.end_bar(ui, id, frame, (lies, end, edge));
            let mut to = None;
            if r.has_focus() {
                let by = |shift| key_step(per, shift, Ratio::ONE);
                for (key, shift) in KEYS.taken(ui.ctx(), keys::KEPT) {
                    let now = to.unwrap_or(edge);
                    to = match (key, end) {
                        (Key::ArrowLeft, _) => Some(now.saturating_sub(by(shift))),
                        (Key::ArrowRight, _) => Some(now.saturating_add(by(shift))),
                        (Key::Home, End::Start) => Some(span.all.start),
                        (Key::End, End::End) => Some(span.all.end),
                        _ => to,
                    };
                }
            }
            let mut stood = None;
            if r.dragged_by(PointerButton::Primary)
                && let Some(p) = r.interact_pointer_pos()
            {
                dragged = true;
                let (drag, tick) = self.end_drag(ui, frame, (lies, end, edge), p.x, memory);
                (stood, to) = (Some(drag), tick);
            }
            if let Some(to) = to {
                let last = memory.last_trim.as_ref();
                let stood = stood.unwrap_or_else(|| self.stood(frame.facts, (end, edge), last));
                let to = span.able(end, to);
                change = self
                    .trim_end(frame.facts, (end, to), &stood, memory)
                    .or(change);
            }
            // Read before the focus is asked for: egui ends a drag on Escape.
            if r.lost_focus() && memory.last_trim.is_some() && self.escaped(ui, true) {
                change = self.take_back(memory).or(change);
                r.request_focus();
            } else if r.drag_started() || r.drag_stopped() {
                r.request_focus();
            }
            let lit = r.hovered() || r.dragged();
            memory.ends.lit[k] = (lit, r.has_focus() && keyboard);
            if lit || r.has_focus() {
                memory.ends.uses = Some(end);
            }
        }
        if !dragged {
            memory.ends.drag = None;
        }
        memory.ends.change = change;
    }

    /// The bar of `end`, where the strip has the tick `edge`.
    fn end_bar(
        &self,
        ui: &Ui,
        id: egui::Id,
        frame: &Frame,
        (lies, end, edge): (&Lies, End, i64),
    ) -> Response {
        let rect = bar_rect(lies, end, edge);
        let r = ui.interact(rect, id.with(("kept", end as u8)), Sense::drag());
        r.widget_info(|| {
            let says = match end {
                End::Start => tr!("Start of what is kept"),
                End::End => tr!("End of what is kept"),
            };
            WidgetInfo::slider(true, edge as f64, says)
        });
        ui.ctx().accesskit_node_builder(r.id, |node| {
            node.set_value(format_interval(
                edge,
                frame.facts.timebase,
                frame.facts.step,
            ));
        });
        if r.hovered() || r.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        r.on_hover_text(match end {
            End::Start => tr!("Drag to cut the start off"),
            End::End => tr!("Drag to cut the end off"),
        })
    }

    /// The drag of the bar of `end`, at `edge`, with the pointer at `x`: how the channels stood as it
    /// began, and the tick it is at, None where it hasn't moved.
    fn end_drag(
        &self,
        ui: &Ui,
        frame: &Frame,
        (lies, end, edge): (&Lies, End, i64),
        x: f32,
        memory: &mut Memory,
    ) -> (Stood, Option<i64>) {
        let drag = memory.ends.drag.take_if(|d| d.end == end);
        let mut drag = drag.unwrap_or_else(|| Drag {
            end,
            from: ui.input(|i| i.pointer.press_origin()).map_or(x, |o| o.x),
            moved: false,
            stood: self.stood(frame.facts, (end, edge), None),
        });
        drag.moved |= x != drag.from;
        let free = drag.stood.edge as f64 + f64::from(x - drag.from) * lies.view.per;
        let free = free.round() as i64;
        let to = match ui.input(|i| i.modifiers.alt) {
            true => free,
            false => self.end_snapped(frame, free, SNAP * lies.view.per),
        };
        let (stood, moved) = (drag.stood.clone(), drag.moved);
        memory.ends.drag = Some(drag);
        (stood, moved.then_some(to))
    }

    /// The ends over the strip, and their times' fields: what a drag, a key or a time typed changed.
    pub(super) fn paint_ends(
        &mut self,
        ui: &mut Ui,
        id: egui::Id,
        frame: &Frame,
        lies: Option<&Lies>,
        memory: &mut Memory,
    ) -> Option<ShapeChange> {
        let lies = lies.filter(|_| self.taking.is_some() && self.shape.is_some() && self.grips)?;
        let span = self.kept_span(frame.facts);
        let kept = (span.as_ref()).map_or_else(|| lies.extent.clone(), |s| s.kept.clone());
        self.paint_kept(ui, lies, &kept, memory.ends.lit);
        let clock = (frame.facts.timebase, frame.facts.step);
        let font = FontId::new(FIGURES, self.palette.figures.family.clone());
        let longest = format_interval(frame.facts.length, clock.0, clock.1);
        let wide = draw::text_width(ui.painter(), self.palette, &longest, &font).ceil() + AROUND;
        let (a, b) = (lies.x(kept.start), lies.x(kept.end));
        let (at, close) = fields(lies.rect.x_range(), a, b, wide);
        let used = memory.ends.uses.or(memory.ends.used);
        let mut change = memory.ends.change.take();
        for (k, end) in ENDS.into_iter().enumerate() {
            if close && used != Some(end) {
                continue;
            }
            let min = pos2(at[k], lies.rect.center().y - TALL / 2.0);
            let rect = Rect::from_min_size(min, vec2(wide, TALL));
            let shown =
                format_interval(if k == 0 { kept.start } else { kept.end }, clock.0, clock.1);
            let typed = self.end_field(ui, id, (rect, end, &font), &shown, memory);
            let Some(typed) = typed else { continue };
            let wrong = match (&span, typed_time(&typed, &shown)) {
                (_, None) => of(HOW),
                (None, _) => tr!("Take a channel first"),
                (Some(span), Some(time)) => match to_ticks(&time, clock.0) {
                    None => of(HOW),
                    Some(tick) => {
                        let stood = self.stood(frame.facts, (end, span.edge(end)), None);
                        let to = span.able(end, tick);
                        change = (self.trim_end(frame.facts, (end, to), &stood, memory)).or(change);
                        ui.ctx().request_repaint();
                        continue;
                    }
                },
            };
            memory.ends.typing = Some(Typing {
                end,
                text: typed,
                shown,
                wrong: Some(wrong),
            });
        }
        if memory.ends.uses != memory.ends.used {
            ui.ctx().request_repaint();
        }
        change
    }

    /// The hatch over what goes, the lines over and under what is `kept`, and the bars.
    fn paint_kept(&self, ui: &Ui, lies: &Lies, kept: &Range<i64>, lit: [(bool, bool); 2]) {
        let (p, strip, painter) = (self.palette, lies.rect, ui.painter());
        let page = ui.visuals().panel_fill;
        let (a, b) = (lies.x(kept.start), lies.x(kept.end));
        let mut gone = Vec::new();
        for (from, to) in [(strip.left(), a), (b, strip.right())] {
            if to > from {
                let veil = Rect::from_x_y_ranges(from..=to, strip.y_range());
                gone.push(Shape::rect_filled(veil, 0.0, page.gamma_multiply(0.78)));
                draw::hatched(strip, from, to, p, &mut gone);
            }
        }
        painter.extend(gone);
        for y in [
            strip.top() - PAST + LINE / 2.0,
            strip.bottom() + PAST - LINE / 2.0,
        ] {
            painter.hline(a..=b, y, Stroke::new(LINE, p.ink));
        }
        for (k, end) in ENDS.into_iter().enumerate() {
            let rect = bar_rect(lies, end, if k == 0 { kept.start } else { kept.end });
            let round = match end {
                End::Start => CornerRadius {
                    nw: 5,
                    sw: 5,
                    ..CornerRadius::ZERO
                },
                End::End => CornerRadius {
                    ne: 5,
                    se: 5,
                    ..CornerRadius::ZERO
                },
            };
            painter.rect_filled(rect, round, p.ink);
            let groove = Rect::from_center_size(rect.center(), vec2(2.0, rect.height() * 0.4));
            painter.rect_filled(groove, 1.0, p.surface);
            if lit[k].1 {
                let ring = Stroke::new(2.0, p.ink);
                painter.rect_stroke(rect.expand(2.0), round, ring, StrokeKind::Outside);
            }
        }
    }

    /// The field of `end`'s time over `rect`, which says `shown` till the reader types there: what they
    /// have typed once they are done, None where it is the same.
    fn end_field(
        &self,
        ui: &mut Ui,
        id: egui::Id,
        (rect, end, font): (Rect, End, &FontId),
        shown: &str,
        memory: &mut Memory,
    ) -> Option<String> {
        let p = self.palette;
        let typing = memory.ends.typing.take_if(|t| t.end == end);
        let mut typing = typing.unwrap_or_else(|| Typing {
            end,
            text: shown.to_owned(),
            shown: shown.to_owned(),
            wrong: None,
        });
        let edit = TextEdit::singleline(&mut typing.text)
            .id(id.with(("kept time", end as u8)))
            .font(FontSelection::FontId(font.clone()))
            .text_color(p.ink)
            .frame(Around::NONE)
            .margin(Margin::symmetric(5, 0))
            .align(Align2::CENTER_CENTER);
        let painter = ui.painter().clone();
        let ground = painter.add(Shape::Noop);
        let field = put_over(ui, rect, edit);
        let edge = match field.has_focus() {
            true => Stroke::new(2.0, p.ink),
            false => Stroke::new(1.0, p.rule),
        };
        let ground_of = egui::epaint::RectShape::new(rect, 4.0, p.raised, edge, StrokeKind::Inside);
        painter.set(ground, ground_of);
        if field.gained_focus() {
            select_all(ui, field.id, &typing.text);
            ui.ctx().request_repaint();
        }
        if field.changed() {
            typing.wrong = None;
        }
        if let Some(why) = typing.wrong {
            says_wrong(&painter, p, (rect, painter.clip_rect().x_range()), why);
        }
        ui.ctx().accesskit_node_builder(field.id, |node| {
            node.set_label(match end {
                End::Start => tr!("Time of the start of what is kept"),
                End::End => tr!("Time of the end of what is kept"),
            });
            if let Some(why) = typing.wrong {
                node.set_invalid(Invalid::True);
                node.set_description(why);
            }
        });
        if field.hovered() || field.has_focus() {
            memory.ends.uses = Some(end);
        }
        if !field.lost_focus() {
            if field.has_focus() {
                memory.ends.typing = Some(typing);
            }
            return None;
        }
        let entered = KEYS.take(ui.ctx(), keys::TIME, Key::Enter);
        if KEYS.take(ui.ctx(), keys::TIME, Key::Escape) {
            ui.memory_mut(|m| m.request_focus(id.with(("kept", end as u8))));
            return None;
        }
        if entered {
            field.request_focus();
        }
        (typing.text != typing.shown).then_some(typing.text)
    }
}

/// The bar of `end` at the tick `edge`, outside what is kept.
fn bar_rect(lies: &Lies, end: End, edge: i64) -> Rect {
    let x = lies.x(edge);
    let across = match end {
        End::Start => x - BAR..=x,
        End::End => x..=x + BAR,
    };
    let strip = lies.rect.y_range();
    Rect::from_x_y_ranges(across, strip.min - PAST..=strip.max + PAST)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// capture-rows.json's `end_moved` rows, which the web's `endMoved` is held to too.
    #[test]
    fn what_a_channel_keeps_follows_an_end_as_the_shared_table_says() {
        let table = include_str!("../../../../testdata/view/capture-rows.json");
        let table: Value = serde_json::from_str(table).unwrap();
        let groups = table["tests"].as_array().unwrap().iter();
        let rows = groups.flat_map(|g| g["rows"].as_array().unwrap());
        let mut seen = 0;
        for row in rows.filter(|r| r["fn"] == "end_moved") {
            let a = &row["args"];
            let ticks = |v: &Value| v.as_i64().unwrap();
            let end = match a["side"].as_str().unwrap() {
                "start" => End::Start,
                _ => End::End,
            };
            let keep = ticks(&a["keep"][0])..ticks(&a["keep"][1]);
            let got = end_moved(end, keep, ticks(&a["edge"]), ticks(&a["to"]));
            let expect = ticks(&row["expect"][0])..ticks(&row["expect"][1]);
            assert_eq!(got, expect, "{a}");
            seen += 1;
        }
        assert_eq!(seen, 12);
    }

    /// `paint_ends` makes the fields as wide as the recording's length needs.
    #[test]
    fn no_time_of_a_recording_has_more_letters_than_its_length() {
        let second = Ratio::integer(1_000_000_000).unwrap();
        for step in [Ratio::ONE, Ratio::integer(1_000).unwrap()] {
            let letters = |t| format_interval(t, second, step).chars().count();
            for length in [13_000, 13_000_000, 1_300_000_000, 130_000_000_000] {
                for t in [1, 7, 77, 777].map(|n| length / 1_000 * n) {
                    assert!(letters(t) <= letters(length), "{t} of {length} by {step:?}");
                }
            }
        }
    }

    #[test]
    fn a_time_stands_outside_what_is_kept_where_there_is_room() {
        let across = egui::Rangef::new(100.0, 700.0);
        // All of it kept: both inside, clear of the lens's handles.
        assert_eq!(fields(across, 100.0, 700.0, 80.0), ([112.0, 608.0], false));
        // Room at both sides for a time and its bar.
        assert_eq!(fields(across, 300.0, 400.0, 80.0), ([208.0, 412.0], false));
        // Room at one side: the other's stays inside while what is kept has room for it.
        assert_eq!(fields(across, 100.0, 210.0, 80.0), ([112.0, 222.0], false));
        // Room for one time only, which stands clear of both bars.
        assert_eq!(fields(across, 100.0, 190.0, 80.0), ([202.0, 202.0], true));
        assert_eq!(fields(across, 650.0, 700.0, 80.0), ([558.0, 558.0], true));
        // Room at neither.
        assert!(!fields(egui::Rangef::new(0.0, 210.0), 5.0, 205.0, 80.0).1);
        assert!(fields(egui::Rangef::new(0.0, 210.0), 10.0, 200.0, 80.0).1);
    }
}
