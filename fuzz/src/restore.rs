//! The restore target: a reference decoder made from arbitrary bytes, then run in its stack on
//! wires a structured input builds, as `wires` runs them. Nothing may panic, whatever the bytes;
//! the host may stop a restored decoder, since a reader then leaves its chain out.
//!
//! An input is `[decoder u8][state's length u16][state][case]`: the decoder by its place among
//! the six stacks' analyses (SWD's, JTAG's, cJTAG's, the UART's, I2C's, then SPI's), and the case
//! as `Case`'s `Arbitrary` reads it. A seed is a state a decoder wrote, so mutations start from one that
//! restores.

use crate::wires::{
    self, CJTAG_STACK, Case, I2C_STACK, JTAG_STACK, Mode, SPI_STACK, SWD_STACK, UART_STACK,
};
use arbitrary::{Arbitrary, Unstructured};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// Where cJTAG's stack, the UART, I2C and SPI start among them.
const CJTAG: usize = SWD_STACK + JTAG_STACK;
const UART: usize = CJTAG + CJTAG_STACK;
const I2C: usize = UART + UART_STACK;
const SPI: usize = I2C + I2C_STACK;
const DECODERS: usize = SPI + SPI_STACK;

pub fn run(data: &[u8]) {
    let (Some(&which), Some(len)) = (data.first(), data.get(1..3)) else {
        return;
    };
    let len = usize::from(u16::from_le_bytes([len[0], len[1]]));
    let rest = &data[3..];
    let (state, case) = rest.split_at(len.min(rest.len()));
    let Ok(case) = Case::arbitrary(&mut Unstructured::new(case)) else {
        return;
    };
    let which = usize::from(which) % DECODERS;
    let mode = |k: usize| Mode::Restore {
        which: k,
        state: Arc::new(state.to_vec()),
        made: Arc::new(AtomicBool::new(false)),
    };
    match which {
        k if k < SWD_STACK => wires::swd_with(&case, &mode(k)),
        k if k < CJTAG => wires::jtag_with(&case, &mode(k - SWD_STACK)),
        k if k < UART => wires::cjtag_with(&case, &mode(k - CJTAG)),
        k if k < I2C => wires::uart_with(&case, &mode(k - UART)),
        k if k < SPI => wires::i2c_with(&case, &mode(k - I2C)),
        k => wires::spi_with(&case, &mode(k - SPI)),
    }
}

/// Seeds from a decoder target's input `case`: of the states each decoder of `stack` (0 SWD's, 1
/// JTAG's, 2 cJTAG's, 3 the UART's, 4 I2C's, 5 SPI's) wrote after its steps, the first, the
/// middle and the last, each as an input with the case after it.
pub fn seeds(stack: usize, case: &[u8]) -> Vec<Vec<u8>> {
    let Ok(c) = Case::arbitrary(&mut Unstructured::new(case)) else {
        return vec![];
    };
    let into = Arc::new(Mutex::new(vec![]));
    let mode = Mode::Capture(into.clone());
    let base = match stack {
        0 => {
            wires::swd_with(&c, &mode);
            0
        }
        1 => {
            wires::jtag_with(&c, &mode);
            SWD_STACK
        }
        2 => {
            wires::cjtag_with(&c, &mode);
            CJTAG
        }
        3 => {
            wires::uart_with(&c, &mode);
            UART
        }
        4 => {
            wires::i2c_with(&c, &mode);
            I2C
        }
        _ => {
            wires::spi_with(&c, &mode);
            SPI
        }
    };
    let written = into.lock().unwrap();
    let mut out = vec![];
    for k in 0..DECODERS {
        let mine: Vec<&Vec<u8>> = (written.iter())
            .filter(|(at, _)| base + at == k)
            .map(|(_, s)| s)
            .collect();
        let picks = [0, mine.len() / 2, mine.len().saturating_sub(1)];
        for &i in picks.iter().filter(|_| !mine.is_empty()) {
            let s = mine[i];
            let Ok(len) = u16::try_from(s.len()) else {
                continue;
            };
            let mut input = vec![k as u8];
            input.extend(len.to_le_bytes());
            input.extend(s);
            input.extend(case);
            out.push(input);
        }
    }
    out.dedup();
    out
}
