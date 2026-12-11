//! What the viewer's tests read from a frame's output, and the events they send it.

use eframe::egui;
use egui::accesskit;
use std::path::PathBuf;

/// web/fixtures.
pub fn fixtures() -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/fixtures"))
}

/// `name` in web/fixtures.
pub fn fixture(name: &str) -> PathBuf {
    fixtures().join(name)
}

/// The bytes of `name` in web/fixtures.
pub fn fixture_bytes(name: &str) -> Vec<u8> {
    std::fs::read(fixture(name)).unwrap()
}

/// Whether web/fixtures holds `name`, saying the test skips where it doesn't. Some of its files
/// `web/scripts/generate.ts` writes rather than commits; CI's web job writes them and runs the
/// tests that read them.
pub fn generated(name: &str) -> bool {
    let path = fixture(name);
    let there = path.exists();
    if !there {
        eprintln!(
            "skipped: {} is missing; run `npm run generate` in web/ first",
            path.display()
        );
    }
    there
}

/// AccessKit's bounds as egui's rectangle.
pub fn rect(b: accesskit::Rect) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(b.x0 as f32, b.y0 as f32),
        egui::pos2(b.x1 as f32, b.y1 as f32),
    )
}

/// The AccessKit nodes `output` gave with labels, or a label's text, and their bounds.
pub fn labelled(output: &egui::FullOutput) -> Vec<(String, egui::Rect)> {
    let nodes = output.platform_output.accesskit_update.as_ref();
    nodes.map_or(vec![], |update| {
        (update.nodes.iter())
            .filter_map(|(_, node)| {
                let text = (node.role() == accesskit::Role::Label)
                    .then(|| node.value())
                    .flatten();
                let label = node.label().or(text)?;
                Some((label.to_owned(), rect(node.bounds()?)))
            })
            .collect()
    })
}

/// A node's role, words, whether it is off, and where.
pub struct Node {
    pub role: accesskit::Role,
    pub label: String,
    pub value: String,
    pub off: bool,
    pub rect: egui::Rect,
}

pub fn nodes_of(output: &egui::FullOutput) -> Vec<Node> {
    let update = output.platform_output.accesskit_update.as_ref().unwrap();
    (update.nodes.iter())
        .filter_map(|(_, n)| {
            Some(Node {
                rect: rect(n.bounds()?),
                role: n.role(),
                label: n.label().unwrap_or_default().replace('\u{a0}', " "),
                value: n.value().unwrap_or_default().replace('\u{a0}', " "),
                off: n.is_disabled(),
            })
        })
        .collect()
}

/// A click at `at`, a frame's events each: the move there, the press, the release.
pub fn click(at: egui::Pos2) -> Vec<Vec<egui::Event>> {
    let button = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    vec![
        vec![egui::Event::PointerMoved(at)],
        vec![button(true)],
        vec![button(false)],
    ]
}
