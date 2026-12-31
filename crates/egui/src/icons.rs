//! The drawings that stand beside words or in place of them, on the shelf, at the foot, beside the
//! cursors' flags and in a sheet (`sheet::Entry`), for a host's own controls too: strokes the painter
//! draws, so that no font has to hold them.

use egui::{
    Align2, Button, Color32, Id, Painter, Pos2, Response, Role, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2, WidgetInfo, vec2,
};

use crate::modal::button_height;
use crate::palette::Palette;

/// What a drawing stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Mark {
    Find,
    Error,
    /// What a decoder reads.
    Decoder,
    /// Lines of text.
    Text,
    Note,
    Channel,
    Time,
    Copy,
    Save,
    Shut,
    /// A decoder that stopped.
    Stop,
    /// To the one before, and the next.
    Before,
    After,
    /// To what an item is part of, or one place up, and one down.
    Up,
    Lower,
    /// From fall to fall, as `Up` is from rise to rise.
    Fall,
    /// Kept beside the next.
    Pin,
    /// An error that the reader expects.
    Expected,
    /// To write a note otherwise, and to do away with it.
    Pencil,
    Bin,
    /// What is under it shows.
    Down,
    /// What the channels do from A to B.
    Ruler,
    /// How long from edge to edge.
    Stopwatch,
    /// How long a rise or a fall takes.
    Slope,
    Scissors,
    /// What had no room.
    More,
    /// What comes first in a list.
    Order,
    /// Every occurrence laid over the others.
    Laid,
    /// How long each pulse lasts, one unlike the rest.
    Lasts,
    /// To write a note.
    AddNote,
    /// To give what is open to somebody else, by its address or as a file.
    Send,
    Link,
    File,
    /// What was asked is done.
    Done,
    /// Settings.
    Sliders,
    /// How the program itself works.
    Setup,
    Keyboard,
    /// It has been read.
    Eye,
    /// Its row goes.
    Hide,
    /// How tall what it goes from and to is drawn.
    Scale,
    /// Channels in one row, and one with a row of its own.
    Together,
    Apart,
    /// Another recording joined on to this one.
    Join,
    /// A channel worked out from others.
    Worked,
    /// A digital channel from an analog one, by two levels.
    Levels,
    /// Moved along the time.
    Move,
    /// To what came before.
    Back,
    /// The last change taken back, and made again.
    Undo,
    Redo,
    /// To how it was saved.
    Reset,
    /// To put something there that isn't.
    Plus,
    /// The decoders that have a mark of their own, by what they read (`decoder`).
    I2c,
    Spi,
    Uart,
    Swd,
    Jtag,
    Memory,
    /// A decoder that reads another, or several at once.
    Stack,
}

/// The mark of the decoder of this `name`, which `reads` another or else wires.
#[cfg(feature = "decode")]
pub(crate) fn decoder(name: &str, reads: bool) -> Mark {
    match name {
        "i2c" | "smbus" => Mark::I2c,
        "spi" => Mark::Spi,
        "uart" => Mark::Uart,
        "swd" => Mark::Swd,
        "jtag" | "cjtag" => Mark::Jtag,
        "mem-ap" | "flash" => Mark::Memory,
        _ if reads => Mark::Stack,
        _ => Mark::Decoder,
    }
}

/// The side of the square a drawing is given in.
const SIDE: f32 = 16.0;
const WEIGHT: f32 = 1.5;

const DECODER: &[&[[f32; 2]]] = &[
    &[
        [1.0, 12.5],
        [4.0, 12.5],
        [4.0, 3.5],
        [8.0, 3.5],
        [8.0, 12.5],
    ],
    &[[8.0, 12.5], [12.0, 12.5], [12.0, 3.5], [15.0, 3.5]],
    &[[1.0, 3.5], [2.0, 3.5]],
];

/// Two sheets, the one behind as far as it shows.
const COPY: &[&[[f32; 2]]] = &[
    &[
        [5.5, 5.5],
        [13.5, 5.5],
        [13.5, 13.5],
        [5.5, 13.5],
        [5.5, 5.5],
    ],
    &[
        [3.5, 10.5],
        [2.5, 10.5],
        [2.5, 2.5],
        [10.5, 2.5],
        [10.5, 3.5],
    ],
];

/// Its lead at the lower left, and where it's held.
const PENCIL: &[&[[f32; 2]]] = &[
    &[
        [2.8, 13.2],
        [3.6, 9.9],
        [10.9, 2.6],
        [13.4, 5.1],
        [6.1, 12.4],
        [2.8, 13.2],
    ],
    &[[9.2, 4.3], [11.7, 6.8]],
];

const BIN: &[&[[f32; 2]]] = &[
    &[[2.8, 4.3], [13.2, 4.3]],
    &[[6.2, 4.3], [6.2, 2.5], [9.8, 2.5], [9.8, 4.3]],
    &[[4.2, 4.3], [4.8, 13.5], [11.2, 13.5], [11.8, 4.3]],
    &[[6.8, 7.0], [6.8, 11.0]],
    &[[9.2, 7.0], [9.2, 11.0]],
];

/// Its marks, of two lengths, along one edge.
const RULER: &[&[[f32; 2]]] = &[
    &[
        [1.8, 5.5],
        [14.2, 5.5],
        [14.2, 10.5],
        [1.8, 10.5],
        [1.8, 5.5],
    ],
    &[[4.9, 5.5], [4.9, 7.5]],
    &[[8.0, 5.5], [8.0, 8.3]],
    &[[11.1, 5.5], [11.1, 7.5]],
];

const STOPWATCH: &[&[[f32; 2]]] = &[
    &[[6.2, 1.8], [9.8, 1.8]],
    &[[8.0, 1.8], [8.0, 4.4]],
    &[[8.0, 6.8], [8.0, 9.4], [9.7, 10.5]],
    &[[12.3, 3.9], [13.2, 4.8]],
];

const PIN: &[&[[f32; 2]]] = &[
    &[[5.0, 2.5], [11.0, 2.5]],
    &[
        [6.3, 2.5],
        [6.3, 6.5],
        [4.0, 9.5],
        [12.0, 9.5],
        [9.7, 6.5],
        [9.7, 2.5],
    ],
    &[[8.0, 9.5], [8.0, 14.0]],
];

/// A drawing's strokes, each through its points.
const FALL: &[&[[f32; 2]]] = &[
    &[[8.0, 2.5], [8.0, 13.0]],
    &[[4.0, 9.0], [8.0, 13.0], [12.0, 9.0]],
];

const LAID: &[&[[f32; 2]]] = &[
    &[
        [1.5, 12.0],
        [5.5, 12.0],
        [5.5, 4.0],
        [10.5, 4.0],
        [10.5, 12.0],
        [14.5, 12.0],
    ],
    &[[7.1, 12.0], [7.1, 4.0], [8.9, 4.0], [8.9, 12.0]],
];

/// Pulses over their line, one far above the others.
const LASTS: &[[f32; 2]] = &[
    [3.2, 10.0],
    [6.0, 9.6],
    [8.6, 10.2],
    [10.6, 4.0],
    [13.0, 9.8],
];

/// A sheet with a tail, and a plus on it.
const ADD_NOTE: &[&[[f32; 2]]] = &[
    &[
        [2.5, 3.0],
        [13.5, 3.0],
        [13.5, 10.5],
        [8.2, 10.5],
        [5.0, 13.4],
        [5.0, 10.5],
        [2.5, 10.5],
        [2.5, 3.0],
    ],
    &[[8.0, 4.8], [8.0, 8.7]],
    &[[6.0, 6.75], [10.0, 6.75]],
];

/// Out of a tray, upwards.
const SEND: &[&[[f32; 2]]] = &[
    &[[8.0, 10.0], [8.0, 2.0]],
    &[[5.0, 4.8], [8.0, 1.9], [11.0, 4.8]],
    &[
        [4.8, 7.2],
        [3.0, 7.2],
        [3.0, 13.8],
        [13.0, 13.8],
        [13.0, 7.2],
        [11.2, 7.2],
    ],
];

/// Two rings of a chain, each open where the other goes through it.
const LINK: &[&[[f32; 2]]] = &[
    &[
        [6.6, 9.4],
        [7.5, 10.0],
        [8.5, 10.2],
        [9.5, 10.0],
        [10.4, 9.4],
        [12.8, 7.0],
        [13.5, 5.8],
        [13.5, 4.5],
        [12.8, 3.3],
        [11.6, 2.5],
        [10.2, 2.5],
        [9.0, 3.2],
        [7.9, 4.3],
    ],
    &[
        [9.4, 6.6],
        [8.5, 6.0],
        [7.5, 5.8],
        [6.5, 6.0],
        [5.6, 6.6],
        [3.2, 9.0],
        [2.5, 10.2],
        [2.5, 11.5],
        [3.2, 12.7],
        [4.4, 13.5],
        [5.8, 13.5],
        [7.0, 12.8],
        [8.1, 11.7],
    ],
];

/// A sheet of paper, its corner turned.
const FILE: &[&[[f32; 2]]] = &[
    &[
        [4.0, 1.8],
        [9.4, 1.8],
        [12.8, 5.0],
        [12.8, 14.2],
        [4.0, 14.2],
        [4.0, 1.8],
    ],
    &[[9.2, 1.8], [9.2, 5.2], [12.8, 5.2]],
];

/// Two lines, each with a knob on it.
const SLIDERS: &[&[[f32; 2]]] = &[
    &[[2.0, 5.0], [8.0, 5.0]],
    &[[12.5, 5.0], [14.0, 5.0]],
    &[[2.0, 11.0], [3.5, 11.0]],
    &[[8.0, 11.0], [14.0, 11.0]],
];

/// The two lids, which meet at the corners.
const EYE: &[&[[f32; 2]]] = &[
    &[
        [1.5, 8.0],
        [3.125, 6.36],
        [4.75, 5.19],
        [6.375, 4.48],
        [8.0, 4.25],
        [9.625, 4.48],
        [11.25, 5.19],
        [12.875, 6.36],
        [14.5, 8.0],
    ],
    &[
        [1.5, 8.0],
        [3.125, 9.64],
        [4.75, 10.81],
        [6.375, 11.52],
        [8.0, 11.75],
        [9.625, 11.52],
        [11.25, 10.81],
        [12.875, 9.64],
        [14.5, 8.0],
    ],
];

/// An eye struck through.
const HIDE: &[&[[f32; 2]]] = &[
    &[
        [2.0, 8.0],
        [3.4, 6.15],
        [4.85, 4.85],
        [6.4, 4.05],
        [8.0, 3.8],
        [9.6, 4.05],
        [11.15, 4.85],
        [12.6, 6.15],
        [14.0, 8.0],
    ],
    &[
        [2.0, 8.0],
        [3.4, 9.85],
        [4.85, 11.15],
        [6.4, 11.95],
        [8.0, 12.2],
        [9.6, 11.95],
        [11.15, 11.15],
        [12.6, 9.85],
        [14.0, 8.0],
    ],
    &[[3.0, 13.4], [13.0, 2.6]],
];

/// Up and down between two lines.
const SCALE: &[&[[f32; 2]]] = &[
    &[[3.0, 2.2], [13.0, 2.2]],
    &[[3.0, 13.8], [13.0, 13.8]],
    &[[8.0, 4.4], [8.0, 11.6]],
    &[[5.8, 6.4], [8.0, 4.2], [10.2, 6.4]],
    &[[5.8, 9.6], [8.0, 11.8], [10.2, 9.6]],
];

const SETUP: &[&[[f32; 2]]] = &[
    &[[2.0, 4.5], [8.0, 4.5]],
    &[[11.0, 4.5], [14.0, 4.5]],
    &[[2.0, 11.5], [5.0, 11.5]],
    &[[8.0, 11.5], [14.0, 11.5]],
    &[[9.5, 2.8], [9.5, 6.2]],
    &[[6.5, 9.8], [6.5, 13.2]],
];

const KEYBOARD: &[&[[f32; 2]]] = &[
    &[
        [1.8, 4.0],
        [14.2, 4.0],
        [14.2, 12.0],
        [1.8, 12.0],
        [1.8, 4.0],
    ],
    &[[5.2, 9.5], [10.8, 9.5]],
];

const TOGETHER: &[&[[f32; 2]]] = &[
    &[
        [1.5, 12.0],
        [5.0, 12.0],
        [5.0, 4.0],
        [11.0, 4.0],
        [11.0, 12.0],
        [14.5, 12.0],
    ],
    &[[1.5, 8.0], [2.8, 8.0]],
    &[[7.4, 8.0], [8.7, 8.0]],
    &[[13.2, 8.0], [14.5, 8.0]],
];

const APART: &[&[[f32; 2]]] = &[
    &[[2.0, 2.5], [14.0, 2.5]],
    &[[2.0, 13.5], [14.0, 13.5]],
    &[[8.0, 5.0], [8.0, 11.0]],
    &[[6.0, 6.8], [8.0, 4.8], [10.0, 6.8]],
    &[[6.0, 9.2], [8.0, 11.2], [10.0, 9.2]],
];

const ORDER: &[&[[f32; 2]]] = &[
    &[[2.5, 4.0], [13.5, 4.0]],
    &[[2.5, 8.0], [10.0, 8.0]],
    &[[2.5, 12.0], [6.5, 12.0]],
];

const JOIN: &[&[[f32; 2]]] = &[
    &[[2.0, 3.5], [14.0, 3.5]],
    &[[2.0, 6.8], [14.0, 6.8]],
    &[[4.5, 12.0], [11.5, 12.0]],
    &[[8.0, 8.5], [8.0, 15.5]],
];

/// Steps, and the dashes of the level that they cross.
const LEVELS: &[&[[f32; 2]]] = &[
    &[
        [1.0, 12.0],
        [5.0, 12.0],
        [5.0, 4.0],
        [10.0, 4.0],
        [10.0, 12.0],
        [15.0, 12.0],
    ],
    &[[1.0, 8.0], [3.0, 8.0]],
    &[[5.0, 8.0], [7.0, 8.0]],
    &[[9.0, 8.0], [11.0, 8.0]],
    &[[13.0, 8.0], [15.0, 8.0]],
];

const WORKED: &[&[[f32; 2]]] = &[
    &[[2.0, 4.5], [6.0, 4.5]],
    &[[4.0, 2.5], [4.0, 6.5]],
    &[[10.0, 4.5], [14.0, 4.5]],
    &[[2.5, 10.1], [5.5, 13.1]],
    &[[5.5, 10.1], [2.5, 13.1]],
    &[[10.0, 10.4], [14.0, 10.4]],
    &[[10.0, 12.8], [14.0, 12.8]],
];

const MOVE: &[&[[f32; 2]]] = &[
    &[[1.8, 8.0], [14.2, 8.0]],
    &[[4.6, 5.2], [1.8, 8.0], [4.6, 10.8]],
    &[[11.4, 5.2], [14.2, 8.0], [11.4, 10.8]],
];

const BACK: &[&[[f32; 2]]] = &[
    &[[13.0, 8.0], [3.0, 8.0]],
    &[[7.0, 4.0], [3.0, 8.0], [7.0, 12.0]],
];

const UNDO: &[&[[f32; 2]]] = &[
    &[[6.0, 3.2], [3.0, 6.2], [6.0, 9.2]],
    &[
        [3.0, 6.2],
        [9.4, 6.2],
        [11.2, 6.7],
        [12.6, 8.1],
        [13.1, 9.9],
        [12.6, 11.8],
        [11.2, 13.1],
        [9.4, 13.6],
        [6.0, 13.6],
    ],
];

const REDO: &[&[[f32; 2]]] = &[
    &[[10.0, 3.2], [13.0, 6.2], [10.0, 9.2]],
    &[
        [13.0, 6.2],
        [6.6, 6.2],
        [4.8, 6.7],
        [3.4, 8.1],
        [2.9, 9.9],
        [3.4, 11.8],
        [4.8, 13.1],
        [6.6, 13.6],
        [10.0, 13.6],
    ],
];

const RESET: &[&[[f32; 2]]] = &[
    &[[3.0, 2.6], [3.0, 5.8], [6.2, 5.8]],
    &[
        [3.2, 5.6],
        [4.9, 3.7],
        [7.2, 2.8],
        [9.8, 3.1],
        [11.9, 4.4],
        [13.1, 6.6],
        [13.3, 9.1],
        [12.2, 11.5],
        [10.3, 13.0],
        [7.8, 13.5],
        [5.3, 12.9],
        [3.5, 11.2],
        [2.6, 8.8],
    ],
];

/// The data's edges over the clock's.
const I2C: &[&[[f32; 2]]] = &[
    &[
        [1.5, 6.5],
        [4.0, 6.5],
        [4.0, 2.5],
        [7.5, 2.5],
        [7.5, 6.5],
        [11.0, 6.5],
        [11.0, 2.5],
        [14.5, 2.5],
    ],
    &[
        [1.5, 13.5],
        [6.7, 13.5],
        [6.7, 9.5],
        [11.7, 9.5],
        [11.7, 13.5],
        [14.5, 13.5],
    ],
];

/// A chip and its pins.
const SPI: &[&[[f32; 2]]] = &[
    &[
        [4.8, 2.8],
        [11.2, 2.8],
        [11.2, 13.2],
        [4.8, 13.2],
        [4.8, 2.8],
    ],
    &[[2.2, 5.2], [4.8, 5.2]],
    &[[2.2, 8.0], [4.8, 8.0]],
    &[[2.2, 10.8], [4.8, 10.8]],
    &[[11.2, 5.2], [13.8, 5.2]],
    &[[11.2, 8.0], [13.8, 8.0]],
    &[[11.2, 10.8], [13.8, 10.8]],
];

const JTAG: &[&[[f32; 2]]] = &[
    &[[2.0, 5.2], [11.4, 5.2]],
    &[[8.8, 2.6], [11.4, 5.2], [8.8, 7.8]],
    &[[14.0, 10.8], [4.6, 10.8]],
    &[[7.2, 8.2], [4.6, 10.8], [7.2, 13.4]],
];

const MEMORY: &[&[[f32; 2]]] = &[
    &[
        [3.0, 2.5],
        [13.0, 2.5],
        [13.0, 13.5],
        [3.0, 13.5],
        [3.0, 2.5],
    ],
    &[[3.0, 6.2], [13.0, 6.2]],
    &[[3.0, 9.8], [13.0, 9.8]],
    &[[6.4, 2.5], [6.4, 13.5]],
];

/// A sheet over two more.
const STACK: &[&[[f32; 2]]] = &[
    &[[8.0, 2.2], [14.0, 5.2], [8.0, 8.2], [2.0, 5.2], [8.0, 2.2]],
    &[[2.4, 8.0], [8.0, 10.8], [13.6, 8.0]],
    &[[2.4, 10.8], [8.0, 13.6], [13.6, 10.8]],
];

const NOTE: &[&[[f32; 2]]] = &[&[
    [2.0, 3.0],
    [14.0, 3.0],
    [14.0, 11.5],
    [6.5, 11.5],
    [3.5, 14.0],
    [3.5, 11.5],
    [2.0, 11.5],
    [2.0, 3.0],
]];
const CHANNEL: &[&[[f32; 2]]] = &[&[
    [1.0, 11.0],
    [5.0, 11.0],
    [5.0, 5.0],
    [11.0, 5.0],
    [11.0, 11.0],
    [15.0, 11.0],
]];

fn strokes(mark: Mark) -> &'static [&'static [[f32; 2]]] {
    match mark {
        Mark::Error | Mark::Shut => &[&[[3.5, 3.5], [12.5, 12.5]], &[[12.5, 3.5], [3.5, 12.5]]],
        Mark::Find => &[&[[10.2, 10.2], [14.0, 14.0]]],
        Mark::Decoder => DECODER,
        Mark::Text => &[
            &[[2.0, 4.0], [6.0, 8.0], [2.0, 12.0]],
            &[[8.5, 12.0], [14.0, 12.0]],
        ],
        Mark::Note => NOTE,
        Mark::Channel => CHANNEL,
        Mark::Time => &[&[[8.0, 5.0], [8.0, 8.5], [10.5, 10.0]]],
        Mark::Copy => COPY,
        Mark::Save => &[
            &[[8.0, 2.0], [8.0, 10.0]],
            &[[4.5, 7.0], [8.0, 10.5], [11.5, 7.0]],
            &[[2.5, 13.5], [13.5, 13.5]],
        ],
        Mark::Stop => &[&[[5.0, 8.0], [11.0, 8.0]]],
        Mark::Before => &[&[[10.0, 3.5], [5.5, 8.0], [10.0, 12.5]]],
        Mark::After => &[&[[6.0, 3.5], [10.5, 8.0], [6.0, 12.5]]],
        Mark::Down => &[&[[3.5, 6.0], [8.0, 10.5], [12.5, 6.0]]],
        Mark::Fall => FALL,
        Mark::Up => &[
            &[[8.0, 13.5], [8.0, 3.0]],
            &[[4.0, 7.0], [8.0, 3.0], [12.0, 7.0]],
        ],
        Mark::Lower => &[
            &[[8.0, 2.5], [8.0, 13.0]],
            &[[4.0, 9.0], [8.0, 13.0], [12.0, 9.0]],
        ],
        Mark::Pin => PIN,
        Mark::Scale => SCALE,
        Mark::Expected => &[
            &[[4.8, 4.8], [11.2, 11.2]],
            &[[11.2, 4.8], [4.8, 11.2]],
            &[[1.8, 8.0], [14.2, 8.0]],
        ],
        Mark::Pencil => PENCIL,
        Mark::Bin => BIN,
        Mark::Ruler => RULER,
        Mark::Stopwatch => STOPWATCH,
        Mark::Slope => &[&[[1.0, 13.0], [4.5, 13.0], [11.5, 3.0], [15.0, 3.0]]],
        Mark::Scissors => &[&[[5.4, 5.2], [13.0, 12.6]], &[[5.4, 10.8], [13.0, 3.4]]],
        Mark::More => &[],
        Mark::Order => ORDER,
        Mark::Laid => LAID,
        Mark::Lasts => &[&[[2.0, 13.5], [14.0, 13.5]]],
        Mark::AddNote => ADD_NOTE,
        Mark::Send => SEND,
        Mark::Link => LINK,
        Mark::File => FILE,
        Mark::Done => &[&[[3.0, 8.4], [6.4, 12.0], [13.0, 4.4]]],
        Mark::Sliders => SLIDERS,
        Mark::Setup => SETUP,
        Mark::Eye => EYE,
        Mark::Hide => HIDE,
        Mark::Keyboard => KEYBOARD,
        Mark::Together => TOGETHER,
        Mark::Apart => APART,
        Mark::Join => JOIN,
        Mark::Worked => WORKED,
        Mark::Levels => LEVELS,
        Mark::Move => MOVE,
        Mark::Back => BACK,
        Mark::Undo => UNDO,
        Mark::Redo => REDO,
        Mark::Reset => RESET,
        Mark::Plus => &[&[[8.0, 3.0], [8.0, 13.0]], &[[3.0, 8.0], [13.0, 8.0]]],
        Mark::I2c => I2C,
        Mark::Spi => SPI,
        Mark::Uart => &[
            &[[2.8, 4.0], [6.5, 7.8], [2.8, 11.6]],
            &[[8.0, 12.0], [13.2, 12.0]],
        ],
        Mark::Swd => &[&[[1.8, 8.0], [5.2, 8.0]], &[[10.8, 8.0], [14.2, 8.0]]],
        Mark::Jtag => JTAG,
        Mark::Memory => MEMORY,
        Mark::Stack => STACK,
    }
}

/// Draws `mark` about `at` in `ink`, `ROOM` on a side.
pub fn draw(painter: &Painter, mark: Mark, at: Pos2, ink: Color32) {
    sized(painter, (mark, SIDE), at, ink);
}

/// `draw`, with the side of its square.
pub fn sized(painter: &Painter, (mark, side): (Mark, f32), at: Pos2, ink: Color32) {
    let (corner, scale) = (at - Vec2::splat(side / 2.0), side / SIDE);
    let stroke = Stroke::new(WEIGHT * scale, ink);
    for points in strokes(mark) {
        let on = points.iter().map(|&[x, y]| corner + scale * vec2(x, y));
        let on: Vec<Pos2> = on.collect();
        painter.add(Shape::line(on, stroke));
    }
    let at = |[x, y]: [f32; 2]| corner + scale * vec2(x, y);
    let (dots, dot): (&[[f32; 2]], f32) = match mark {
        Mark::More => (&[[3.5, 8.0], [8.0, 8.0], [12.5, 8.0]], 1.3),
        Mark::Lasts => (LASTS, 1.3),
        Mark::Keyboard => (&[[4.6, 6.8], [8.0, 6.8], [11.4, 6.8]], 0.75),
        Mark::Eye => (&[[8.0, 8.0]], 1.75),
        _ => (&[], 0.0),
    };
    for &dot_at in dots {
        painter.circle_filled(at(dot_at), scale * dot, ink);
    }
    let round: &[([f32; 2], f32)] = match mark {
        Mark::Find => &[([6.8, 6.8], 4.6)],
        Mark::Time | Mark::Stop => &[([8.0, 8.0], 6.2)],
        Mark::Stopwatch => &[([8.0, 9.3], 4.9)],
        Mark::Scissors => &[([4.0, 4.1], 1.9), ([4.0, 11.9], 1.9)],
        Mark::Sliders => &[([10.2, 5.0], 1.9), ([5.8, 11.0], 1.9)],
        Mark::Swd => &[([8.0, 8.0], 2.8)],
        _ => &[],
    };
    for &(c, r) in round {
        painter.circle_stroke(at(c), scale * r, stroke);
    }
}

/// The side of a drawing, and so the room it takes at the left of words.
pub const ROOM: f32 = SIDE;

/// The side of a button of `plain`.
pub const SQUARE: f32 = 28.0;

/// A button that is `mark` alone, called `name`, with no edge: the pointer on it washes it.
pub fn plain(ui: &mut Ui, p: &Palette, mark: Mark, name: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(SQUARE), Sense::click());
    r.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), name));
    if r.hovered() || r.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 6.0, p.wash);
    }
    draw(ui.painter(), mark, rect.center(), ink(ui, p));
    r.on_hover_text(name)
}

/// A button that is `mark` alone, called `name`.
pub(crate) fn button(ui: &mut Ui, p: &Palette, mark: Mark, name: &str) -> Response {
    pressed(ui, p, mark, name, false)
}

/// `button`, which looks pressed where it is `on`.
pub(crate) fn pressed(ui: &mut Ui, p: &Palette, mark: Mark, name: &str, on: bool) -> Response {
    let tall = button_height(ui);
    let button = Button::selectable(on, "").frame_when_inactive(true);
    let response = ui.add(button.min_size(vec2(tall, tall)));
    let ink = match on {
        true => ui.visuals().selection.stroke.color,
        false => ink(ui, p),
    };
    draw(ui.painter(), mark, response.rect.center(), ink);
    named(&response, name);
    response.on_hover_text(name)
}

/// How wide a button of `keyed` is.
pub(crate) const KEYED: f32 = 46.0;

/// A button that is `mark` with the key that does the same beside it, before it where `before`:
/// called `name`, of this `id`, and there to press where it `can` be.
pub(crate) fn keyed(
    ui: &mut Ui,
    p: &Palette,
    (mark, key, before): (Mark, &str, bool),
    (id, name, can): (Id, &str, bool),
) {
    let size = vec2(KEYED, button_height(ui));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let sense = if can { Sense::click() } else { Sense::hover() };
    let r = ui.interact(rect, id, sense);
    let look = match can {
        true => *ui.style().interact(&r),
        false => ui.visuals().widgets.inactive,
    };
    let ink = if can {
        p.ink
    } else {
        p.ink.gamma_multiply(0.35)
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        look.corner_radius,
        look.weak_bg_fill,
        look.bg_stroke,
        StrokeKind::Inside,
    );
    let side = if before { 1.0 } else { -1.0 };
    let at = |dx: f32| rect.center() + vec2(dx * side, 0.0);
    draw(painter, mark, at(9.0), ink);
    let quiet = if can { p.ink_2 } else { ink };
    painter.text(
        at(-10.0),
        Align2::CENTER_CENTER,
        key,
        p.figures.clone(),
        quiet,
    );
    r.widget_info(|| WidgetInfo::labeled(Role::Button, can, name));
    r.on_hover_text(format!("{name} ({key})"));
}

fn ink(ui: &Ui, p: &Palette) -> Color32 {
    if ui.is_enabled() { p.ink } else { p.ink_2 }
}

/// Calls the control whose response is `response` `name`, for a reader that doesn't see it.
pub(crate) fn named(response: &Response, name: &str) {
    (response.ctx).accesskit_node_builder(response.id, |n| n.set_label(name));
}
