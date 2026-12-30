//! The recordings of a set that holds several, for the reader to choose from.

use eframe::egui::{self, Ui};

use crate::command::{Command, Next};
use crate::navigation::OpenAt;
use crate::source::{self, Hand, Item, Source};

/// The most the list takes of the window's height; past it, it scrolls.
pub const HEIGHT: f32 = 160.0;

/// A recording of a set, to open with its sidecar's hand-written file.
#[derive(Clone, Debug)]
pub struct Member {
    pub source: Source,
    pub hand: Option<Hand>,
}

/// The recordings of a set to choose from, in the list's order: what the pick list shows, and
/// which one it opened last.
#[derive(Clone, Debug)]
pub struct Set {
    pub members: Vec<Member>,
    pub chosen: Option<usize>,
    /// Where the first one chosen opens.
    pub target: OpenAt,
}

impl Set {
    /// The set's list from `taken`'s members and the included files beside them, `items` the
    /// set's files by place.
    pub fn of(members: &[(usize, Option<usize>)], jsonl: &[usize], items: &[Item]) -> Self {
        let jsonl: Vec<&Item> = jsonl.iter().map(|&j| &items[j]).collect();
        Self {
            members: (members.iter())
                .filter_map(|&(r, h)| {
                    let source = items[r].source()?;
                    let hand = h.and_then(|h| source::hand(&items[h], &jsonl, &source.path()));
                    Some(Member { source, hand })
                })
                .collect(),
            chosen: None,
            target: OpenAt::default(),
        }
    }

    /// The list's lead: the web's `pickTitle`.
    fn title(&self) -> String {
        format!(
            "There are {} recordings here. Choose one to open:",
            self.members.len()
        )
    }

    /// The list over the recording: the web's lead, a row a recording, "with its annotations" where
    /// it has its own sidecar, and Close. It stays while recordings open from it, and takes nothing
    /// unless `idle`.
    pub fn show(&self, ui: &mut Ui, idle: bool, pressed: &mut Vec<Command>) {
        egui::Panel::top("pick list")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(ui.visuals().panel_fill)
                    .inner_margin(egui::Margin::symmetric(16, 8)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(self.title());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            pressed.push(Command::ClosePicks);
                        }
                    });
                });
                egui::ScrollArea::vertical()
                    .id_salt("pick list")
                    .max_height(HEIGHT)
                    // Past the 64 points it takes by default, which in a panel sized to its last
                    // frame is all the room it gets: the rows that fit would scroll.
                    .min_scrolled_height(HEIGHT)
                    .show(ui, |ui| {
                        for (place, member) in self.members.iter().enumerate() {
                            ui.horizontal(|ui| {
                                // The note reads on from the name, as the web's label does.
                                ui.spacing_mut().item_spacing.x = 0.0;
                                let row = egui::Button::selectable(
                                    self.chosen == Some(place),
                                    member.source.name(),
                                );
                                if ui.add_enabled(idle, row).clicked() {
                                    pressed.push(Command::Open(Next::Member(place)));
                                }
                                if member.hand.is_some() {
                                    ui.weak("with its annotations");
                                }
                            });
                        }
                    });
            });
    }
}
