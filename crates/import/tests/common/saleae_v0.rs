//! Saleae binary files rewritten as version 0, as Logic 8, Logic Pro 8 and Logic Pro 16 write
//! them: no chunk count, and no rate in a digital file or trigger in an analog one. import's,
//! the CLI's and the viewer's tests take it from here (web/test/saleae-v0.ts writes the same).
#![allow(dead_code)]

use std::path::Path;

/// A version 1 file as version 0 writes it.
pub fn v1_to_v0(v1: &[u8]) -> Vec<u8> {
    let kind = i32::from_le_bytes(v1[12..16].try_into().unwrap());
    let mut v0 = v1[..8].to_vec();
    v0.extend(0i32.to_le_bytes());
    v0.extend(kind.to_le_bytes());
    match kind {
        // initial, begin, end, count, times
        0 => {
            v0.extend(&v1[24..28]);
            v0.extend(&v1[36..]);
        }
        // begin, rate as u64, downsample, count, samples
        1 => {
            v0.extend(&v1[24..32]);
            let rate = f64::from_le_bytes(v1[40..48].try_into().unwrap());
            v0.extend((rate as u64).to_le_bytes());
            v0.extend(&v1[48..]);
        }
        _ => panic!("type {kind}"),
    }
    v0
}

/// A version 0 copy of the export in `from`, each of its files, in `to`.
pub fn v0_copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let v1 = std::fs::read(entry.path()).unwrap();
        std::fs::write(to.join(entry.file_name()), v1_to_v0(&v1)).unwrap();
    }
}
