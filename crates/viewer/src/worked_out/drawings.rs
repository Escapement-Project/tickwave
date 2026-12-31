//! What the sheet draws of what it can work out, and of a sensor.

use eframe::egui::{Color32, Rect, Stroke, StrokeKind, Ui, Vec2, vec2};
use escapement_tickwave_egui::Palette;
use escapement_tickwave_present::worked::Make;

use crate::drawn::Drawing;

/// The size each is drawn as.
pub const MAKE: Vec2 = vec2(84.0, 40.0);
pub const CIRCUIT: Vec2 = vec2(320.0, 52.0);

type Line = &'static [[f32; 2]];

/// A resistor in a wire with its two taps, and the current out of it.
const CURRENT: [Line; 2] = [
    &[
        [2.0, 24.0],
        [22.0, 24.0],
        [25.0, 17.0],
        [31.0, 31.0],
        [37.0, 17.0],
        [43.0, 31.0],
        [46.0, 24.0],
        [78.0, 24.0],
    ],
    &[[72.0, 18.0], [79.0, 24.0], [72.0, 30.0]],
];
const TAPS: [Line; 2] = [&[[27.0, 17.0], [27.0, 8.0]], &[[41.0, 17.0], [41.0, 8.0]]];

/// Two traces, and the one they make.
const POWER: [Line; 3] = [
    &[
        [4.0, 12.0],
        [16.0, 12.0],
        [20.0, 7.0],
        [25.0, 16.0],
        [30.0, 10.0],
        [40.0, 10.0],
    ],
    &[
        [4.0, 32.0],
        [18.0, 32.0],
        [18.0, 24.0],
        [28.0, 24.0],
        [28.0, 32.0],
        [40.0, 32.0],
    ],
    &[
        [66.0, 32.0],
        [70.0, 32.0],
        [70.0, 14.0],
        [78.0, 14.0],
        [78.0, 32.0],
        [82.0, 32.0],
    ],
];
const TIMES: [Line; 2] = [&[[50.0, 18.0], [58.0, 26.0]], &[[58.0, 18.0], [50.0, 26.0]]];

/// Two traces, and how far they are apart in two places.
const DIFFERENCE: [Line; 2] = [
    &[
        [4.0, 10.0],
        [30.0, 10.0],
        [34.0, 15.0],
        [46.0, 15.0],
        [50.0, 10.0],
        [78.0, 10.0],
    ],
    &[
        [4.0, 32.0],
        [30.0, 32.0],
        [34.0, 27.0],
        [46.0, 27.0],
        [50.0, 32.0],
        [78.0, 32.0],
    ],
];
const BETWEEN: [Line; 6] = [
    &[[14.0, 14.0], [14.0, 28.0]],
    &[[11.0, 17.0], [14.0, 14.0], [17.0, 17.0]],
    &[[11.0, 25.0], [14.0, 28.0], [17.0, 25.0]],
    &[[66.0, 14.0], [66.0, 28.0]],
    &[[63.0, 17.0], [66.0, 14.0], [69.0, 17.0]],
    &[[63.0, 25.0], [66.0, 28.0], [69.0, 25.0]],
];

/// A trace with one step up and one down, and the level it crosses.
const DIGITAL: [Line; 1] = [&[
    [4.0, 32.0],
    [24.0, 32.0],
    [24.0, 8.0],
    [56.0, 8.0],
    [56.0, 32.0],
    [80.0, 32.0],
]];
const LEVEL: [Line; 7] = [
    &[[4.0, 20.0], [10.0, 20.0]],
    &[[15.0, 20.0], [21.0, 20.0]],
    &[[27.0, 20.0], [33.0, 20.0]],
    &[[39.0, 20.0], [45.0, 20.0]],
    &[[47.0, 20.0], [53.0, 20.0]],
    &[[59.0, 20.0], [65.0, 20.0]],
    &[[70.0, 20.0], [76.0, 20.0]],
];

/// A shunt, its two taps to an amplifier, and what comes out of that.
const SHUNT: [Line; 2] = [
    &[
        [4.0, 38.0],
        [56.0, 38.0],
        [61.0, 28.0],
        [71.0, 48.0],
        [81.0, 28.0],
        [91.0, 48.0],
        [101.0, 28.0],
        [106.0, 38.0],
        [140.0, 38.0],
    ],
    &[
        [154.0, 2.0],
        [154.0, 34.0],
        [196.0, 18.0],
        [154.0, 2.0],
        [154.0, 34.0],
    ],
];
const SHUNT_WIRES: [Line; 4] = [
    &[[58.0, 38.0], [58.0, 12.0], [154.0, 12.0]],
    &[[104.0, 38.0], [104.0, 24.0], [154.0, 24.0]],
    &[[196.0, 18.0], [266.0, 18.0]],
    &[[259.0, 13.0], [267.0, 18.0], [259.0, 23.0]],
];

/// A sensor, whatever is in it, between what it measures and its output.
const SENSOR: [Line; 1] = [&[[118.0, 24.0], [130.0, 18.0], [140.0, 21.0], [160.0, 10.0]]];
const SENSOR_BOX: [[f32; 2]; 2] = [[104.0, 4.0], [176.0, 32.0]];
const SENSOR_WIRES: [Line; 4] = [
    &[[44.0, 18.0], [96.0, 18.0]],
    &[[89.0, 13.0], [97.0, 18.0], [89.0, 23.0]],
    &[[176.0, 18.0], [246.0, 18.0]],
    &[[239.0, 13.0], [247.0, 18.0], [239.0, 23.0]],
];

/// How wide a line is, in the drawing's units.
const LINE: f32 = 1.5;

/// Draws what `make` works out in `at`.
pub fn make(ui: &Ui, p: &Palette, make: Make, at: Rect) {
    let d = Drawing::in_room(ui.painter(), at, MAKE);
    match make {
        Make::Current => lines(&d, p, &TAPS, &CURRENT),
        Make::Power => lines(&d, p, &TIMES, &POWER),
        Make::Difference => lines(&d, p, &BETWEEN, &DIFFERENCE),
    }
}

/// Draws a digital channel from an analog one in `at`.
pub fn digital(ui: &Ui, p: &Palette, at: Rect) {
    let d = Drawing::in_room(ui.painter(), at, MAKE);
    lines(&d, p, &LEVEL, &DIGITAL);
}

/// Draws a shunt and its amplifier in `at`.
pub fn shunt(ui: &Ui, p: &Palette, at: Rect) {
    let d = Drawing::in_room(ui.painter(), at, CIRCUIT);
    lines(&d, p, &SHUNT_WIRES, &SHUNT);
}

/// Draws a sensor by its output in `at`.
pub fn output(ui: &Ui, p: &Palette, at: Rect) {
    let d = Drawing::in_room(ui.painter(), at, CIRCUIT);
    lines(&d, p, &SENSOR_WIRES, &SENSOR);
    let [min, max] = SENSOR_BOX.map(|at| d.at(at));
    let edge = Stroke::new(LINE * d.scale, p.ink);
    let round = 4.0 * d.scale;
    d.painter.rect(
        Rect::from_min_max(min, max),
        round,
        Color32::TRANSPARENT,
        edge,
        StrokeKind::Middle,
    );
}

fn lines(d: &Drawing<'_>, p: &Palette, quiet: &[Line], loud: &[Line]) {
    for line in quiet {
        d.line(line, LINE, p.ink_2);
    }
    for line in loud {
        d.line(line, LINE, p.ink);
    }
}
