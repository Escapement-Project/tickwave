//! What stands beside the cursors' flags (`Graph::cursor_tools`): how long it is from A to B and
//! what can be done with that stretch, or at the one cursor there is.

use std::sync::Arc;

use egui::{Button, Galley, Popup};
use escapement_tickwave_words::tr;

use super::shaping::LastTrim;
use super::*;
use crate::controls::menu_item;
use crate::cursors::{CLEAR, beside};
use crate::icons::{self, Mark};

/// The room each side of a button's mark and words, and between the two.
const PAD: f32 = 7.0;
const WORDS: f32 = 6.0;
/// The room each side of the length, and between two that stand there.
const LENGTH: f32 = 6.0;
const BETWEEN: f32 = 1.0;
const TALL: f32 = 22.0;
const ROUND: f32 = 4.0;

/// What a host has stand beside the cursors' flags (`Graph::cursor_tools`). A host builds one with
/// `default`, which has the length from A to B and the cross alone, and sets its fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CursorTools {
    /// Whether what Measure shows is in sight; None leaves Measure out.
    pub measure: Option<bool>,
    /// The same of Every pair, which stands there while a digital channel shows.
    pub pairs: Option<bool>,
    /// Whether the scissors save A to B as a recording of its own, or why they can't now; None
    /// leaves them out. In a graph that shapes its rows (`Graph::shaping`) they trim every channel
    /// instead, which the graph does itself.
    pub save: Option<Result<(), &'static str>>,
}

/// What the reader pressed beside the cursors' flags, or its key, for the host to do
/// (`Shown::tool`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum CursorTool {
    /// Show what each channel does from A to B, or reads at the one cursor there is; or where that
    /// is in sight, put it away.
    Measure,
    /// The same with every pair of edges like those that A and B are on.
    Pairs,
    /// Save A to B as a recording of its own.
    Save,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Host(CursorTool),
    Trim,
    Clear,
}

struct Tool {
    does: Does,
    mark: Mark,
    /// None for one whose mark says it.
    words: Option<&'static str>,
    title: &'static str,
    /// What another press does, while it stands pressed.
    undoes: Option<&'static str>,
    key: Option<Key>,
    /// Why it can't be pressed now.
    off: Option<&'static str>,
}

impl Tool {
    fn of(does: Does, mark: Mark, title: &'static str) -> Self {
        Self {
            does,
            mark,
            words: None,
            title,
            undoes: None,
            key: None,
            off: None,
        }
    }

    /// What a press does now.
    fn says(&self) -> &'static str {
        self.undoes.unwrap_or(self.title)
    }
}

/// How much of them shows, the most first: the length with each tool's mark and words, with the
/// marks, with one mark for them all, and that mark alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Words,
    Marks,
    One,
    Alone,
}

const FORMS: [Form; 4] = [Form::Words, Form::Marks, Form::One, Form::Alone];

/// What came of them in a frame, and what is drawn.
#[derive(Default)]
pub(super) struct Beside {
    /// None where nothing stands there.
    pub(super) shown: Option<Drawn>,
    pub(super) tool: Option<CursorTool>,
    pub(super) trimmed: Option<ShapeChange>,
    pub(super) cleared: bool,
    pub(super) escaped: bool,
}

pub(super) struct Drawn {
    rect: Rect,
    length: Option<Arc<Galley>>,
    buttons: Vec<Pressable>,
}

struct Pressable {
    rect: Rect,
    mark: Mark,
    words: Option<Arc<Galley>>,
    lit: bool,
    ring: bool,
    off: bool,
}

/// A button's place, or its width until it has one, with its tool, None for the one that opens
/// them all, and its words.
type Standing<'t, At> = (At, Option<&'t Tool>, Option<Arc<Galley>>);

/// Where each of them stands, the length first.
struct Placed<'t> {
    rect: Rect,
    length: Option<Arc<Galley>>,
    buttons: Vec<Standing<'t, Rect>>,
}

impl Graph<'_> {
    /// Has these stand beside the cursors' flags, with `overview`: how long it is from A to B, and
    /// what can be done with that stretch, or at the one cursor there is. They show their words
    /// where there is room, else their marks, else one mark whose menu has them all. The cross
    /// takes the cursors away, and leaves a note being written (`writing`) as Escape does. M and E,
    /// wherever the focus is but in a field, press Measure and Every pair. None of them is drawn
    /// with `grips` off. Without it, the default, the length stands there alone.
    pub fn cursor_tools(mut self, tools: CursorTools) -> Self {
        self.tools = Some(tools);
        self
    }

    /// Presses the scissors beside the flags, as an entry of the host's own menu does.
    pub fn press_scissors(mut self, pressed: bool) -> Self {
        self.cuts = pressed;
        self
    }

    /// Those there are now, from the left.
    fn tools(&self, frame: &Frame, memory: &Memory) -> Vec<Tool> {
        let Some((given, cursors)) = self.tools.zip(self.cursors.as_deref()) else {
            return Vec::new();
        };
        let ticks = cursors.ticks();
        if ticks[0].is_none() || self.overview.is_none() || !self.grips {
            return Vec::new();
        }
        let both = apart(ticks).is_some();
        let measure = given.measure.map(|on| {
            let (title, undoes) = match both {
                true => (
                    tr!("What each channel does from A to B"),
                    tr!("Put away what each channel does"),
                ),
                false => (
                    tr!("What each channel reads at A"),
                    tr!("Put away what each channel reads"),
                ),
            };
            Tool {
                undoes: on.then_some(undoes),
                key: Some(Key::M),
                words: Some(tr!("Measure")),
                ..Tool::of(Does::Host(CursorTool::Measure), Mark::Ruler, title)
            }
        });
        let digital = both && !self.digital_rows(frame.layout, frame.facts).is_empty();
        let pairs = given.pairs.filter(|_| digital).map(|on| Tool {
            undoes: on.then_some(tr!("Put away every pair")),
            key: Some(Key::E),
            words: Some(tr!("Every pair")),
            ..Tool::of(
                Does::Host(CursorTool::Pairs),
                Mark::Stopwatch,
                tr!("Every pair of edges like these two"),
            )
        });
        let cut = self.scissors(given, frame, memory).filter(|_| both);
        let clear = match ticks[1].is_some() {
            true => tr!("Take A and B away"),
            false => tr!("Take A away"),
        };
        let clear = Tool::of(Does::Clear, Mark::Shut, clear);
        let tools = [measure, pairs, cut, Some(clear)];
        tools.into_iter().flatten().collect()
    }

    /// The scissors, where there is something for them to do.
    fn scissors(&self, given: CursorTools, frame: &Frame, memory: &Memory) -> Option<Tool> {
        if self.shape.is_none() {
            let does = Does::Host(CursorTool::Save);
            return given.save.map(|save| Tool {
                off: save.err(),
                ..Tool::of(does, Mark::Scissors, tr!("Save A to B as a recording…"))
            });
        }
        let trimmed = memory.last_trim.as_ref().is_some_and(LastTrim::to_stretch);
        let title = tr!("Keep only A to B of every channel");
        Some(Tool {
            undoes: trimmed.then_some(tr!("Put back what each channel kept")),
            off: (frame.facts.spans.is_none()).then_some(tr!("The channels are still being read")),
            ..Tool::of(Does::Trim, Mark::Scissors, title)
        })
    }

    /// The buttons beside the flags, their keys, and the menu of the one that holds them all; and
    /// what the reader pressed, done where it is the graph's.
    pub(super) fn beside_flags(
        &mut self,
        ui: &mut Ui,
        id: egui::Id,
        frame: &Frame,
        view: &View,
        memory: &mut Memory,
    ) -> Beside {
        // As last drawn, so a cursor the host has moved since counts too.
        let marks = memory.shown.as_ref().map(|s| s.marks);
        let ticks = self.cursors.as_ref().map(|c| c.ticks());
        if marks.zip(ticks).is_some_and(|(was, now)| was != now) {
            memory.last_trim = None;
        }
        let tools = self.tools(frame, memory);
        let mut drawn = Beside::default();
        if tools.is_empty() {
            return drawn;
        }
        let cut = |t: &&Tool| matches!(t.does, Does::Trim | Does::Host(CursorTool::Save));
        let cut = tools
            .iter()
            .find(cut)
            .filter(|t| self.cuts && t.off.is_none());
        let mut pressed = cut.map(|t| t.does);
        if keyboard::letters(ui.ctx()) {
            let typed =
                |t: &&Tool| (t.key).is_some_and(|key| KEYS.take_once(ui.ctx(), keys::VIEW, key));
            pressed = tools.iter().find(typed).map(|t| t.does).or(pressed);
        }
        // The keys go on to the plot after a press with the pointer, as after one on the rows.
        let mut grab = false;
        if let Some(placed) = self.place_beside(ui, frame, view, &tools) {
            let heading = self.beside_heading(frame);
            let keyed = keyboard::keyboard_last(ui.ctx());
            let mut buttons = Vec::with_capacity(placed.buttons.len());
            for (rect, tool, words) in placed.buttons {
                let r = ui.interact(rect, tool_id(id, tool), Sense::click_and_drag());
                let open = match tool {
                    Some(tool) => {
                        if named(r.clone(), tool).clicked() && tool.off.is_none() {
                            pressed = Some(tool.does);
                            grab |= !r.has_focus();
                        }
                        false
                    }
                    None => {
                        let chosen = more(&r, &heading, &tools);
                        grab |= chosen.is_some();
                        pressed = chosen.or(pressed);
                        Popup::is_id_open(ui.ctx(), Popup::default_response_id(&r))
                    }
                };
                let on = tool.is_some_and(|t| t.undoes.is_some());
                buttons.push(Pressable {
                    rect,
                    mark: tool.map_or(Mark::More, |t| t.mark),
                    words,
                    lit: on || open || r.hovered(),
                    ring: r.has_focus() && keyed,
                    off: tool.is_some_and(|t| t.off.is_some()),
                });
            }
            drawn.shown = Some(Drawn {
                rect: placed.rect,
                length: placed.length,
                buttons,
            });
        }
        self.keep_focus(ui, id, frame, &tools, &drawn);
        if let Some(does) = pressed {
            self.press_tool(ui, does, frame, memory, &mut drawn);
        }
        if grab {
            frame.response.request_focus();
        }
        drawn
    }

    /// Does what `does` says, or has the host do it.
    fn press_tool(
        &mut self,
        ui: &Ui,
        does: Does,
        frame: &Frame,
        memory: &mut Memory,
        drawn: &mut Beside,
    ) {
        match does {
            Does::Host(tool) => drawn.tool = Some(tool),
            Does::Trim => {
                let stretch = self.cursors.as_ref().and_then(|c| apart(c.ticks()));
                let trimmed = stretch.is_some_and(|s| self.trim_all(frame.facts, &s, memory));
                drawn.trimmed = trimmed.then_some(ShapeChange::TrimmedAll);
            }
            Does::Clear if self.written.is_some() => drawn.escaped = true,
            Does::Clear => {
                if let Some(cursors) = &mut self.cursors {
                    cursors.clear();
                }
                (drawn.cleared, drawn.shown) = (true, None);
                (memory.typing, memory.last_trim) = (None, None);
                frame.response.request_focus();
            }
        }
        ui.ctx().request_repaint();
    }

    /// The first of `FORMS` that has the room, and where each of it stands.
    fn place_beside<'t>(
        &self,
        ui: &Ui,
        frame: &Frame,
        view: &View,
        tools: &'t [Tool],
    ) -> Option<Placed<'t>> {
        let (layout, p) = (frame.layout, self.palette);
        let cursors = self.cursors.as_deref()?;
        let clock = (frame.facts.timebase, frame.facts.step);
        let flags = cursors.flags(ui, view, layout, clock, p);
        let across = layout.overview?.x_range();
        let laid = |words: String, font: &egui::FontId| {
            ui.painter().layout_no_wrap(words, font.clone(), p.ink)
        };
        let length = cursors.length(clock).map(|l| laid(l, &p.figures));
        let words: Vec<Option<Arc<Galley>>> = (tools.iter())
            .map(|t| Some(laid(t.words?.to_owned(), &p.labels)))
            .collect();
        let mark = icons::ROOM + 2.0 * PAD;
        FORMS.into_iter().find_map(|form| {
            let length = length.clone().filter(|_| form != Form::Alone);
            let mut buttons: Vec<Standing<f32>> = Vec::new();
            match form {
                Form::Words => buttons.extend(tools.iter().zip(&words).map(|(t, words)| {
                    let wide = words.as_ref().map_or(0.0, |w| WORDS + w.size().x.ceil());
                    (mark + wide, Some(t), words.clone())
                })),
                Form::Marks => buttons.extend(tools.iter().map(|t| (mark, Some(t), None))),
                Form::One | Form::Alone => buttons.push((mark, None, None)),
            }
            let says = length.as_ref().map(|l| l.size().x.ceil() + 2.0 * LENGTH);
            let widths = says.into_iter().chain(buttons.iter().map(|b| b.0));
            let wide = widths.map(|w| w + BETWEEN).sum::<f32>() - BETWEEN;
            // Where the flags fill the lane, that mark stands left of it, in the names' column.
            let aside = || {
                let keeps = self.overview.as_ref().map_or(0.0, |o| o.keeps);
                let left = across.min - keeps.max(CLEAR) - wide;
                let room = form == Form::Alone && left >= overview::button_left(layout, 3);
                room.then_some((left, layout.strip?.center().y))
            };
            let (left, middle) = beside(&flags, across, wide).or_else(aside)?;
            let of = |left: f32, wide: f32| {
                let at = pos2(left, middle - TALL / 2.0);
                Rect::from_min_size(at, vec2(wide, TALL))
            };
            let rect = of(left.round(), wide);
            let mut x = rect.left() + says.map_or(0.0, |w| w + BETWEEN);
            let buttons = (buttons.into_iter())
                .map(|(wide, tool, words)| {
                    let rect = of(x, wide);
                    x += wide + BETWEEN;
                    (rect, tool, words)
                })
                .collect();
            Some(Placed {
                rect,
                length,
                buttons,
            })
        })
    }

    /// What the menu of them all is of: "A to B, 1.500 ms", or "A, 2.000 ms".
    fn beside_heading(&self, frame: &Frame) -> String {
        let clock = (frame.facts.timebase, frame.facts.step);
        let ticks = self.cursors.as_ref().map_or([None, None], |c| c.ticks());
        let at = |t: i64| format_interval(t, clock.0, clock.1);
        match ticks {
            [Some(a), Some(b)] => tr!(
                "A to B, {length}",
                length = at(a.max(b).saturating_sub(a.min(b)))
            ),
            [a, b] => format!("A, {}", at(a.or(b).unwrap_or(0))),
        }
    }

    /// Gives the plot the focus back from one of `tools` that isn't drawn any more.
    fn keep_focus(&self, ui: &Ui, id: egui::Id, frame: &Frame, tools: &[Tool], drawn: &Beside) {
        let Some(focused) = ui.memory(egui::Memory::focused) else {
            return;
        };
        let ours = tools.iter().map(Some).chain([None]);
        if !ours.map(|t| tool_id(id, t)).any(|t| t == focused) {
            return;
        }
        let there = (ui.ctx().read_response(focused)).is_some_and(|r| {
            let on = |b: &Pressable| b.rect.contains(r.rect.center());
            (drawn.shown.as_ref()).is_some_and(|d| d.buttons.iter().any(on))
        });
        if !there {
            frame.response.request_focus();
        }
    }

    /// Draws the cursors, `lit` the one the pointer is on or drags, and what stands beside their
    /// flags. Under them, where groups are held.
    pub(super) fn paint_cursors(
        &self,
        ui: &Ui,
        frame: &Frame,
        view: &View,
        lit: Option<usize>,
        beside: &Beside,
    ) {
        self.paint_pins(ui, frame.layout, view);
        let clock = (frame.facts.timebase, frame.facts.step);
        if let Some(cursors) = &self.cursors {
            let length = beside.shown.is_none();
            cursors.paint(ui, view, frame.layout, clock, (lit, length), self.palette);
        }
        if let Some(shown) = &beside.shown {
            self.paint_beside(ui, shown);
        }
    }

    /// Draws them over the rows, on the page's ground.
    fn paint_beside(&self, ui: &Ui, shown: &Drawn) {
        let (painter, p) = (ui.painter(), self.palette);
        painter.rect_filled(shown.rect, ROUND, p.surface);
        if let Some(length) = &shown.length {
            let y = shown.rect.center().y - length.size().y / 2.0;
            let at = pos2(shown.rect.left() + LENGTH, y);
            painter.galley(at, length.clone(), p.ink);
        }
        for b in &shown.buttons {
            if b.lit && !b.off {
                painter.rect_filled(b.rect, ROUND, p.wash);
            }
            let ink = p.ink.gamma_multiply(if b.off { 0.35 } else { 1.0 });
            let mark = pos2(b.rect.left() + PAD + icons::ROOM / 2.0, b.rect.center().y);
            icons::draw(painter, b.mark, mark, ink);
            if let Some(words) = &b.words {
                let left = mark.x + icons::ROOM / 2.0 + WORDS;
                let at = pos2(left, b.rect.center().y - words.size().y / 2.0);
                painter.galley(at, words.clone(), ink);
            }
            if b.ring {
                let ring = Stroke::new(1.5, p.ink);
                painter.rect_stroke(b.rect, ROUND, ring, StrokeKind::Inside);
            }
        }
    }
}

/// The scissors' button, whichever they do.
pub(super) fn scissors(graph: egui::Id) -> egui::Id {
    graph.with(("beside the flags", "cut"))
}

fn tool_id(graph: egui::Id, tool: Option<&Tool>) -> egui::Id {
    let which = match tool.map(|t| t.does) {
        None => "more",
        Some(Does::Host(CursorTool::Measure)) => "measure",
        Some(Does::Host(CursorTool::Pairs)) => "pairs",
        Some(Does::Host(CursorTool::Save) | Does::Trim) => return scissors(graph),
        Some(Does::Clear) => "clear",
    };
    graph.with(("beside the flags", which))
}

/// `r`, the button of `tool`, with its name for a reader that doesn't see it, and on hover what it
/// does or why it can't.
fn named(r: Response, tool: &Tool) -> Response {
    let can = tool.off.is_none();
    r.widget_info(|| match tool.key {
        Some(_) => WidgetInfo::selected(egui::Role::Button, can, tool.undoes.is_some(), tool.title),
        None => WidgetInfo::labeled(egui::Role::Button, can, tool.says()),
    });
    let says = tool.off.unwrap_or(tool.says());
    match tool.key {
        Some(key) => r.on_hover_text(format!("{says} ({})", key.name())),
        None => r.on_hover_text(says),
    }
}

/// The menu of all `tools`, under `heading`, on the button whose response is `r`: what was chosen.
fn more(r: &Response, heading: &str, tools: &[Tool]) -> Option<Does> {
    r.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, heading));
    let shown = Popup::menu(r).show(|ui| {
        ui.weak(heading);
        let mut chosen = None;
        for tool in tools {
            let mut item = Button::new(tool.says());
            if let Some(key) = tool.key {
                item = item.shortcut_text(key.name());
            }
            if menu_item(ui, tool.off.is_none(), item) {
                chosen = Some(tool.does);
            }
        }
        chosen
    });
    shown.and_then(|s| s.inner)
}
