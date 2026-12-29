//! A run of bits as an item's field holds it.

use escapement_tickwave_decode::{MAX_BITS, Val};

/// Bits packed as a field holds them, the first `MAX_BITS` of those given.
pub(crate) struct Packed {
    bytes: [u8; Self::BYTES],
    n: u32,
}

impl Packed {
    const BYTES: usize = MAX_BITS as usize / 8;

    pub fn of(bits: impl IntoIterator<Item = bool>) -> Self {
        let mut to = Self {
            bytes: [0; Self::BYTES],
            n: 0,
        };
        for bit in bits.into_iter().take(MAX_BITS as usize) {
            to.bytes[to.n as usize / 8] |= u8::from(bit) << (to.n % 8);
            to.n += 1;
        }
        to
    }

    pub fn val(&self) -> Val<'_> {
        Val::Bits(&self.bytes, self.n)
    }
}
