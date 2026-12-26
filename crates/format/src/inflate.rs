//! Decompression as tickwave's readers do it: one zstd frame of a length the file states, held to
//! what the reader is set to hold.

use crate::error::{CANT_HOLD, DecodeError, corrupt};
use crate::record::{self, compress_bound};

/// The most a reader decodes from one frame unless it is set otherwise: the most any frame the
/// format allows decodes to, an annotation bundle's 64 MiB (FORMAT.md, "Limits").
pub const MAX_DECODED: usize = record::MAX_BUNDLE;

/// The most a repair, a re-cut or verify holds of what it decoded or made while it can't yet tell
/// whether it stands or where it goes.
pub const HOLD: usize = 4 * MAX_DECODED;

/// An empty buffer with room for `len` decoded bytes, at most `max`. The length comes from the
/// file, so a reader refuses one it is not set to hold, or cannot allocate, rather than aborting:
/// in WASM an abort ends every recording on the page.
pub fn buffer(len: usize, max: usize) -> Result<Vec<u8>, DecodeError> {
    if len > max {
        return Err(DecodeError::Resource(format!(
            "it decodes to {len} bytes, more than this reader holds ({max})"
        )));
    }
    let mut out = Vec::new();
    out.try_reserve_exact(len)
        .map_err(|_| DecodeError::Resource(format!("{CANT_HOLD} the {len} bytes it decodes to")))?;
    Ok(out)
}

/// Decompresses exactly one zstd frame, which must fill `frame`, come to exactly `len` bytes and
/// carry a checksum that matches. A skippable frame, a frame that names a dictionary, or any byte
/// after the frame is refused, and so is a `len` past `MAX_DECODED`.
pub fn inflate(frame: &[u8], len: usize) -> Result<Vec<u8>, DecodeError> {
    inflate_limited(frame, len, MAX_DECODED)
}

/// `inflate`, holding at most `max` decoded bytes. libzstd checks the frame's checksum.
pub fn inflate_limited(frame: &[u8], len: usize, max: usize) -> Result<Vec<u8>, DecodeError> {
    use zstd::zstd_safe;
    if frame.len() > compress_bound(len) {
        return Err(corrupt(format!(
            "a frame of {} bytes for {len} decoded bytes, more than zstd's bound for them",
            frame.len()
        )));
    }
    let mut out = buffer(len, max)?;
    // RFC 8878: the magic number, then the frame header descriptor, whose bit 2 says the frame
    // ends in a checksum and whose bits 0-1 give the size of a dictionary id. libzstd would read
    // a skippable frame as one holding nothing, and frames without a checksum.
    if frame.get(..4) != Some(&0xFD2F_B528u32.to_le_bytes()[..]) {
        return Err(corrupt("the bytes are not one zstd frame"));
    }
    let Some(&descriptor) = frame.get(4) else {
        return Err(corrupt("a frame carries no checksum"));
    };
    if descriptor & 0b100 == 0 {
        return Err(corrupt("a frame carries no checksum"));
    }
    if descriptor & 0b11 != 0 {
        return Err(corrupt("a frame names a dictionary"));
    }
    match zstd_safe::find_frame_compressed_size(frame) {
        Ok(n) if n == frame.len() => {}
        Ok(_) => return Err(corrupt("the bytes hold more than one frame")),
        Err(code) => return Err(DecodeError::Zstd(zstd_safe::get_error_name(code).into())),
    }
    zstd::bulk::Decompressor::new()
        .and_then(|mut d| d.decompress_to_buffer(frame, &mut out))
        .map_err(|e| DecodeError::Zstd(e.to_string()))?;
    if out.len() != len {
        return Err(corrupt(format!(
            "a frame decoded to {} bytes, not {len}",
            out.len()
        )));
    }
    Ok(out)
}
