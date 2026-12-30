//! What can be done with a channel's row, from the sheet at its name and from its menu.

use egui::accesskit::Role;

use super::*;

impl Scene {
    /// The button at the name of a row, a channel's or a decoder's, in the names' column.
    #[track_caller]
    pub(super) fn name_at(&mut self, name: &str) -> Node {
        let plot = at(&self.whole(vec![]), "The whole capture").left();
        let is = |n: &Node| n.role == Role::Button && n.label == name && n.rect.right() < plot;
        let name = self.seen().0.into_iter().find(is);
        name.expect("its name in the column")
    }

    /// Presses it.
    #[track_caller]
    pub(super) fn press_name(&mut self, name: &str) {
        let at = self.name_at(name).rect.center();
        self.click(at);
        self.whole(vec![]);
    }

    /// Whether the sheet named `of` is open.
    pub(super) fn has_sheet(&mut self, of: &str) -> bool {
        let is = |n: &Node| n.role == Role::Dialog && n.label == of;
        self.seen().0.iter().any(is)
    }

    fn channel(&self, name: &str) -> usize {
        let named = self.named();
        named.iter().position(|c| c.name == name).expect(name)
    }

    fn scale(&self, name: &str) -> Y {
        let of = self.channel(name);
        let mut traces = self.rows.traces.iter();
        traces.find(|t| t.channel == of).expect(name).y
    }
}

/// A row's sheet changes its scale and its place while it stays open, and shuts as it hides the row.
#[test]
fn a_channels_sheet_does_to_its_row_what_it_says() {
    let mut scene = Scene::energy(egui::vec2(1440.0, 900.0));
    let (v, i) = (scene.channel("V"), scene.channel("I"));
    scene.press_name("V");
    scene.press("Fit its values to the window");
    assert_eq!((scene.scale("V"), scene.scale("I")), (Y::Fit, Y::Whole));
    scene.press("Back to the whole scale");
    assert_eq!(scene.scale("V"), Y::Whole);
    assert_eq!(scene.rows.drawn().0[..2], [v, i]);
    scene.press("Move down");
    assert_eq!(scene.rows.drawn().0[..2], [i, v]);
    scene.press("Keep it at the top");
    assert_eq!(scene.rows.drawn().0[..2], [v, i]);
    assert!(scene.has_sheet("V"));
    scene.press("Hide it");
    assert!(!scene.rows.shows(v) && scene.rows.shows(i));
    assert!(!scene.has_sheet("V"));
}

/// A digital row's gives it the row of its pulses' lengths, and lays its edges over one another: no
/// sheet of a row is there with that view, nor as the rows show again.
#[test]
fn a_digital_channels_sheet_lays_its_edges_over_one_another() {
    let (_dir, mut scene) = super::right_click::decoded();
    let swdio = scene.channel("SWDIO");
    // One of the decoder's wires, which have rows once it is open.
    scene.press("SWD's rows");
    scene.press_name("SWDIO");
    scene.press("A row of how long each pulse lasts");
    assert!(scene.lengths.shows(swdio));
    scene.press("Take away the row of how long each pulse lasts");
    assert!(!scene.lengths.shows(swdio));
    scene.press("Lay every rise of SWDIO over the others");
    let view = scene.folding.shown().map(str::to_owned);
    assert!(view.is_some() && !scene.has_sheet("SWDIO"));
    scene.lays().show(None);
    scene.quiet();
    assert!(!scene.has_sheet("SWDIO"));
    scene.press_name("SWDIO");
    assert!(scene.has_sheet("SWDIO"));
    scene.lays().show(view.as_deref());
    scene.quiet();
    assert!(!scene.has_sheet("SWDIO"));
}

/// Kept fitted, a trace has no scale to set; and the last row can't be hidden.
#[test]
fn a_sheet_has_only_what_its_row_can_do() {
    let mut scene = Scene::energy(egui::vec2(1440.0, 900.0));
    let v = scene.channel("V");
    scene.keep_fitted(true);
    for c in (0..scene.channels.len()).filter(|c| *c != v) {
        scene.rows.set(c, false);
    }
    scene.quiet();
    scene.press_name("V");
    let nodes = scene.seen().0;
    let entry = |of: &str| nodes.iter().find(|n| n.label.starts_with(of));
    assert!(entry("Back to the whole scale").is_none());
    assert!(entry("Fit its values").is_none());
    assert!(entry("Hide it").is_some_and(|n| n.off));
}
