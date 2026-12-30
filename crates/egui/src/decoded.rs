//! A graph with a recording's decoders among its rows, and with what lists them under it: the widget
//! that puts the graph, the decode and the shelf together.

use std::ops::Range;

use egui::{Response, Ui, UiBuilder, Widget};

use crate::decode::{Decode, DecodeState, tracked};
use crate::graph::Graph;
use crate::shelf::{Shelf, ShelfState};

impl<'a> Graph<'a> {
    /// This graph with `decode`'s rows among its channels', arranged as `names_column` has them.
    pub fn decoded(self, decode: &'a Decode, state: &'a mut DecodeState) -> DecodedGraph<'a> {
        DecodedGraph {
            graph: self,
            decode,
            state,
            shelf: None,
            named: false,
            painted: None,
            cursors: None,
        }
    }
}

/// A graph with a recording's decoders among its rows and, with `shelf`, what lists them under it:
/// `Graph::decoded`. Its response is the graph's, so `Graph::shown` reads it.
///
/// A decoder has one row until the chevron before its name opens it, and takes the place of the
/// wires it reads alone, which show under it then. Decoders that share wires stand as a tree under
/// them. A grip moves a decoder's rows as one (`Shown::rows_moved`).
///
/// An item chosen in a shelf that the window does not show whole comes into view in the same
/// frame, drawn in a second pass: the window keeps its span with the item in its middle, or fits
/// an item longer than it with a quarter of the item's length either side. It jumps there,
/// without easing. A click on a track selects what the plot already shows, and moves nothing; a
/// double click zooms to the item, as a shelf's Zoom to it does (`Graph::frame`).
pub struct DecodedGraph<'a> {
    graph: Graph<'a>,
    decode: &'a Decode,
    state: &'a mut DecodeState,
    shelf: Option<&'a mut ShelfState>,
    /// A decoder's name opens its settings.
    named: bool,
    painted: Option<&'a [String]>,
    cursors: Option<Range<i64>>,
}

impl<'a> DecodedGraph<'a> {
    /// With the foot under it and the shelf over that, as `state` has them, in the room `ui` has: for
    /// a view whose host draws no `Shelf` of its own. An open shelf covers the rows under it.
    pub fn shelf(mut self, state: &'a mut ShelfState) -> Self {
        self.shelf = Some(state);
        self.named = true;
        self
    }

    /// For a host that draws a `Shelf` after it: a decoder's name opens its settings, as it does
    /// with `shelf`.
    pub fn shelved(mut self) -> Self {
        self.named = true;
        self
    }

    /// Paints `channels` by who drives each part of the first analysis's items, in place of the
    /// channels the decode paints itself: each bound to a port that several drivers take turns
    /// on, of an analysis that reads the wire, as SWD's SWDIO, by its own analysis's items. None
    /// where `channels` is empty.
    pub fn painted(mut self, channels: &'a [String]) -> Self {
        self.painted = Some(channels);
        self
    }

    /// The host's cursors A and B on the axis, where it has both: a list can be of what lies between
    /// them.
    pub fn cursors(mut self, a: i64, b: i64) -> Self {
        self.cursors = (a != b).then(|| a.min(b)..a.max(b));
        self
    }
}

impl Widget for DecodedGraph<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let DecodedGraph {
            graph,
            decode,
            state,
            shelf,
            named,
            painted,
            cursors,
        } = self;
        let mut graph = decode.begun(ui.ctx(), graph, state);
        let persisting = graph.persisting();
        let (viewer, palette) = graph.borrows();
        let names = graph.shown_names();
        let shape = graph.shaped();
        let mut lays = graph.take_lays();
        let graph = graph.with_lays(lays.as_deref_mut());
        let response = match shelf {
            None => tracked(ui, graph, decode, state, painted, named),
            Some(shelf) => {
                let room = shelf.room(ui.available_rect_before_wrap());
                // Its rows stay where they stood as a shelf opens over them.
                let above = UiBuilder::new().max_rect(room.above.union(room.shelf));
                let graph = |ui: &mut Ui| {
                    ui.shrink_clip_rect(room.above);
                    tracked(ui, graph, decode, state, painted, named)
                };
                let response = ui.scope_builder(above, graph).inner;
                if let Some(shown) = state.shown.clone() {
                    let cursors = cursors.or_else(|| shown.cursor_span.clone());
                    let shelf = Shelf::new(palette, shelf, viewer, &shown, response.id);
                    let shelf = match &shape {
                        Some(shape) => shelf.shaped(shape),
                        None => shelf,
                    };
                    let shelf = match lays {
                        Some(lays) => shelf.lays(lays),
                        None => shelf,
                    };
                    let asks = (shelf.decoded(decode, state).names(names))
                        .marked(cursors)
                        .show(ui, room);
                    if let Some(window) = asks.window.or(asks.time) {
                        state.jump_to(window);
                    }
                }
                ui.advance_cursor_after_rect(room.shelf.union(room.foot));
                response
            }
        };
        decode.ended(ui.ctx(), (viewer, response.id, persisting), state);
        response
    }
}
