//! A JTAG TAP's sixteen states, and where TMS takes it from each.

/// Its states, by the numbers they go by here.
pub(crate) const STATES: [&str; 16] = [
    "Test-Logic-Reset",
    "Run-Test/Idle",
    "Select-DR",
    "Capture-DR",
    "Shift-DR",
    "Exit1-DR",
    "Pause-DR",
    "Exit2-DR",
    "Update-DR",
    "Select-IR",
    "Capture-IR",
    "Shift-IR",
    "Exit1-IR",
    "Pause-IR",
    "Exit2-IR",
    "Update-IR",
];

/// The next state for TMS low and high.
const NEXT: [[u8; 2]; 16] = [
    [1, 0],
    [1, 2],
    [3, 9],
    [4, 5],
    [4, 5],
    [6, 8],
    [6, 7],
    [4, 8],
    [1, 2],
    [10, 0],
    [11, 12],
    [11, 12],
    [13, 15],
    [13, 14],
    [11, 15],
    [1, 2],
];

pub(crate) const RESET: u8 = 0;
pub(crate) const IDLE: u8 = 1;
pub(crate) const SELECT_DR: u8 = 2;
pub(crate) const CAPTURE_DR: u8 = 3;
pub(crate) const SHIFT_DR: u8 = 4;
pub(crate) const PAUSE_DR: u8 = 6;
pub(crate) const UPDATE_DR: u8 = 8;
pub(crate) const SELECT_IR: u8 = 9;
pub(crate) const SHIFT_IR: u8 = 11;
pub(crate) const PAUSE_IR: u8 = 13;
pub(crate) const UPDATE_IR: u8 = 15;
/// Every state, as a set of them.
pub(crate) const ALL: u16 = 0xFFFF;

/// The states possible after one TCK rise with `tms`, from a set of possible states.
pub fn step(set: u16, tms: bool) -> u16 {
    NEXT.iter()
        .enumerate()
        .filter(|(s, _)| set & (1 << s) != 0)
        .fold(0, |n, (_, next)| n | 1 << next[usize::from(tms)])
}

/// The one state in `set`, where there is one alone.
pub(crate) fn single(set: u16) -> Option<u8> {
    (set.count_ones() == 1).then(|| set.trailing_zeros() as u8)
}
