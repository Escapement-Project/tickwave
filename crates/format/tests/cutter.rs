//! `Cutter` finds the edges that a comparison bit by bit finds, whatever the threads and wherever
//! the reads end.

use escapement_tickwave_format::cut::Cutter;
use escapement_tickwave_format::writer::Compression;

#[test]
fn a_cutter_finds_the_edges_a_comparison_bit_by_bit_finds() {
    let mut draw = fastrand::Rng::with_seed(3);
    for (unit, threads) in
        (1..=9).flat_map(|unit| [Compression::Spread, Compression::Offload].map(|t| (unit, t)))
    {
        let mut before = vec![0; unit];
        draw.fill(&mut before);
        let mut cutter = Cutter::new(&before, 1_000, threads);
        let mut tick = 1_000;
        for samples in [0, 1, 7, 5_000, 40_000, 60_000, 3, 200] {
            // Each byte as the one a sample before it, or with a bit of it changed.
            let mut bytes = before.clone();
            for i in unit..(samples + 1) * unit {
                let flip = u8::from(draw.bool()) << draw.u32(0..8);
                bytes.push(bytes[i - unit] ^ flip);
            }
            let level = |k: usize, bit: usize| bytes[k * unit + bit / 8] >> (bit % 8) & 1;
            let want: Vec<Vec<i64>> = (0..unit * 8)
                .map(|bit| {
                    let edge = |&k: &usize| level(k, bit) != level(k + 1, bit);
                    (0..samples).filter(edge).map(|k| tick + k as i64).collect()
                })
                .collect();
            // In two reads, the first of which can end inside a sample.
            let mut got = vec![Vec::new(); unit * 8];
            let (one, two) = bytes[unit..].split_at(draw.usize(0..=samples * unit));
            let cuts = [cutter.cut(one), cutter.cut(two)];
            for (bit, ticks) in cuts.iter().flat_map(|cut| cut.edges()) {
                got[bit].extend_from_slice(ticks);
            }
            assert!(got == want, "{unit} bytes a sample, {samples} samples");
            tick += samples as i64;
            assert_eq!(cuts[1].end(), tick);
            before = bytes[samples * unit..].to_vec();
        }
    }
}
