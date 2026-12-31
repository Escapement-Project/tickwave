//! A whole recording in small: what of it is drawn, and where.

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use egui::{Rect, Shape, pos2, vec2};
use egui_kittest::Harness;
use escapement_tickwave_view::format::header::{
    AnalogCoding, Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_view::format::model::Ratio;
use escapement_tickwave_view::format::writer::{Finish, WriteOptions, Writer};
use escapement_tickwave_view::{Cache, Recording};

use super::*;
use crate::SmallRecording;

/// How far down its lane a column starts and ends, and its ink, each of 255.
type Column = [u8; 3];
const HIGH: Column = [0, 0, 255];
const LOW: Column = [255, 255, 255];
const NOTHING: Column = [0, 0, 0];

fn read(file: impl Into<Arc<[u8]>>, columns: u16) -> Option<SmallRecording> {
    let of = Recording::open(Arc::new(file.into()), Cache::new(1 << 20)).unwrap();
    SmallRecording::read(&of, columns, &AtomicBool::new(false)).unwrap()
}

/// The lanes of a small one, from the bytes it is kept in.
fn lanes(small: &SmallRecording) -> Vec<Vec<Column>> {
    let bytes = small.to_bytes();
    let columns = usize::from(u16::from_le_bytes([bytes[1], bytes[2]]));
    let lanes = bytes[3..].as_chunks().0.chunks(columns);
    let lanes: Vec<_> = lanes.map(<[Column]>::to_vec).collect();
    assert_eq!(lanes.len(), usize::from(bytes[0]));
    lanes
}

/// A writer of channels of `kinds`, in ticks of a microsecond.
fn writer(kinds: Vec<DeclaredKind>) -> Writer {
    let timebase = Ratio::integer(1_000_000).unwrap();
    let source = SourceHeader::new(SourceFormat::Other("test".into()), timebase);
    let sources = Vec::from_iter((!kinds.is_empty()).then_some(source));
    let channels = kinds.into_iter().enumerate();
    let channels = channels.map(|(k, kind)| DeclaredChannel::new(format!("C{k}"), kind));
    let declaration = Declaration::new(timebase, channels.collect(), sources);
    Writer::new(declaration, WriteOptions::default()).unwrap()
}

/// A recording of `length` ticks, whose channels `write` fills.
fn recorded(kinds: Vec<DeclaredKind>, length: i64, write: impl FnOnce(&mut Writer)) -> Vec<u8> {
    let digital = |kind: &&DeclaredKind| matches!(kind, DeclaredKind::Digital { .. });
    let known = vec![length; kinds.iter().filter(digital).count()];
    let mut w = writer(kinds);
    write(&mut w);
    let mut file = w.take_output();
    file.extend(w.finish(length, &known, Finish::default()).unwrap().tail);
    file
}

/// Eight wires, each with one edge: the first at 1,000 of 9,000 ticks, each next 1,000 later.
fn eight() -> Vec<u8> {
    recorded(vec![DeclaredKind::digital(false); 8], 9_000, |w| {
        for k in 0..8_i64 {
            w.edge(k as usize, (k + 1) * 1_000).unwrap();
        }
    })
}

/// A wire of 9,000 ticks low at first, in columns of a hundred.
fn wire(edges: &[i64]) -> Vec<Column> {
    let file = recorded(vec![DeclaredKind::digital(false)], 9_000, |w| {
        edges.iter().for_each(|&at| w.edge(0, at).unwrap());
    });
    lanes(&read(file, 90).unwrap()).remove(0)
}

/// Whether the wire goes from one level to the other in a column.
fn stroke(&[from, to, ink]: &Column) -> bool {
    (from, to) == (0, 255) && ink > 0
}

#[test]
fn a_wire_lies_at_its_levels_with_a_stroke_at_each_edge() {
    for past in (0..100).step_by(10) {
        let lane = wire(&[3_000 + past, 6_000 + past]);
        let strokes: Vec<_> = (0..90).filter(|&k| stroke(&lane[k])).collect();
        assert_eq!(strokes, [30, 60], "at {past}");
        let level = |ks: Range<usize>, of: Column| lane[ks].iter().all(|c| *c == of);
        let levels = [level(0..30, LOW), level(31..60, HIGH), level(61..90, LOW)];
        assert_eq!(levels, [true; 3], "at {past}");
    }
}

/// Edges closer than strokes stand apart are one stroke in their middle, from the level before them
/// to the one after.
#[test]
fn edges_too_close_to_tell_apart_are_one_stroke() {
    for (edges, at) in [([3_090, 3_150, 3_310], 32), ([3_050, 3_060, 3_330], 31)] {
        let lane = wire(&edges);
        let near = &lane[29..36];
        assert!(stroke(&lane[at]), "{near:?}");
        assert!(lane[..at].iter().all(|c| *c == LOW), "{near:?}");
        assert!(lane[at + 1..].iter().all(|c| *c == HIGH), "{near:?}");
    }
}

/// Where a wire changes more often than a column can show, it is a block as pale as it is busy, and
/// so is the level it holds briefly between two.
#[test]
fn a_busy_stretch_is_a_paler_block() {
    let busy = (3_000..5_000).chain(5_200..7_000).step_by(20);
    let lane = wire(&busy.collect::<Vec<_>>());
    let mut blocks = lane[30..50].iter().chain(&lane[52..70]);
    assert!(blocks.all(|c| stroke(c) && c[2] < 255), "{lane:?}");
    let held = &lane[50..52];
    assert!(
        held.iter()
            .all(|c| c[..2] == LOW[..2] && (1..255).contains(&c[2])),
        "{held:?}"
    );
    assert_eq!((lane[28], lane[71]), (LOW, LOW));
}

#[test]
fn an_analog_channel_reaches_as_far_as_its_values_and_has_nothing_in_a_gap() {
    let one = Ratio::integer(1).unwrap();
    let volts = DeclaredKind::analog("V".into(), one, AnalogCoding::F32);
    // A sample a tick: 0 V, then 5 V, then none for a quarter, then 10 V.
    let file = recorded(vec![volts], 4_000, |w| {
        w.run(0, 0, 0).unwrap();
        (0..2_000).for_each(|t| w.sample(0, [0.0_f32, 5.0][t / 1_000]).unwrap());
        w.run(0, 3_000, 0).unwrap();
        (0..1_000).for_each(|_| w.sample(0, 10.0_f32).unwrap());
    });
    let lane = &lanes(&read(file, 400).unwrap())[0];
    assert_eq!(lane[50], LOW);
    assert_eq!(lane[150], [128, 128, 255]);
    assert_eq!(lane[250], NOTHING);
    assert_eq!(lane[350], HIGH);
}

#[test]
fn an_analog_channel_with_fewer_samples_than_columns_is_a_line() {
    let volts = DeclaredKind::analog(
        "V".into(),
        Ratio::integer(1_000).unwrap(),
        AnalogCoding::F32,
    );
    // Every ten columns a sample: 10 V, 0 V, 0 V, and 10 V twice after three that were lost.
    let file = recorded(vec![volts], 9_000, |w| {
        w.run(0, 0, 0).unwrap();
        (0..3).for_each(|k| w.sample(0, [10.0_f32, 0.0, 0.0][k]).unwrap());
        w.run(0, 6_000, 3).unwrap();
        (0..2).for_each(|_| w.sample(0, 10.0_f32).unwrap());
    });
    let lane = &lanes(&read(file, 90).unwrap())[0];
    assert_eq!((lane[0], lane[10], lane[20]), (HIGH, LOW, LOW));
    assert_eq!(lane[5], [128, 153, 255]);
    assert_eq!(lane[15], LOW);
    assert!(lane[30..60].iter().all(|c| *c == NOTHING), "{lane:?}");
    assert_eq!(lane[60..=70], [HIGH; 11]);
    // Down the slope, each from where the one before it ends.
    assert!(lane[1..10].array_windows().all(|[a, b]| a[1] == b[0]));
}

#[test]
fn the_first_six_channels_that_can_be_read_are_drawn() {
    let first = lanes(&read(eight(), 90).unwrap());
    let edge = |lane: &Vec<Column>| lane.iter().position(|c| *c != LOW).unwrap();
    let edges: Vec<_> = first.iter().map(edge).collect();
    let near = |(k, &at): (usize, &usize)| at.abs_diff((k + 1) * 10) <= 1;
    assert!(
        edges.len() == 6 && edges.iter().enumerate().all(near),
        "{edges:?}"
    );

    // Of its eight, V and E can't be read, nor P and Q, which are worked out.
    let file = include_bytes!("../../../../web/fixtures/unavailable.tickwave");
    let some = lanes(&read(&file[..], 90).unwrap());
    assert_eq!(some.len(), 4);
    assert!(some.iter().all(|lane| lane.iter().any(|c| *c != NOTHING)));
}

/// The channels a host names are drawn in its order, each once, without those that there aren't.
#[test]
fn the_channels_named_are_drawn_in_that_order() {
    let of = Recording::open(Arc::new(Arc::<[u8]>::from(eight())), Cache::new(1 << 20)).unwrap();
    let cancel = AtomicBool::new(false);
    let named = |channels: &[usize]| {
        let small = SmallRecording::of(&of, channels, 100, &cancel).unwrap();
        small.as_ref().map(lanes)
    };
    let each: Vec<_> = (0..8).map(|c| named(&[c]).unwrap().remove(0)).collect();
    assert_ne!(each[7], each[2]);
    let some = [each[7].clone(), each[2].clone()];
    assert_eq!(named(&[7, 2, 7, 99]).unwrap(), some);
    assert_eq!(named(&[7, 6, 5, 4, 3, 2, 1]).unwrap().len(), 6);
    assert!(named(&[]).is_none() && named(&[99]).is_none());
}

#[test]
fn a_recording_with_nothing_to_draw_gives_none() {
    let no_channels = recorded(vec![], 100, |_| ());
    assert!(read(no_channels, 100).is_none());
    assert!(read(eight(), 0).is_none());

    // One being written, before anything is in it.
    let mut w = writer(vec![DeclaredKind::digital(false)]);
    let head: Arc<[u8]> = w.take_output().into();
    let live = Recording::live(w.snapshot(), Arc::new(head), Cache::new(1 << 20)).unwrap();
    let small = SmallRecording::read(&live, 100, &AtomicBool::new(false));
    assert!(small.unwrap().is_none());
}

#[test]
fn it_is_kept_in_bytes_and_other_bytes_give_none() {
    let small = read(eight(), 90).unwrap();
    let bytes = small.to_bytes();
    let again = SmallRecording::from_bytes(&bytes).unwrap();
    assert_eq!(
        (lanes(&again), again.to_bytes()),
        (lanes(&small), bytes.clone())
    );
    let longer = [&bytes[..], &[0]].concat();
    let column_more = [&bytes[..], &[0; 3]].concat();
    let others: [&[u8]; 7] = [
        &[],
        &bytes[..2],
        &bytes[..bytes.len() - 3],
        &longer,
        &column_more,
        &[0, 1, 0],
        &[1, 0, 0],
    ];
    for (i, other) in others.iter().enumerate() {
        assert!(SmallRecording::from_bytes(other).is_none(), "{i}");
    }
}

/// Where each lane of `small` is drawn in `rect`, half a pixel of softened edge around it left out,
/// and the ink of the first.
fn drawn(small: &mut SmallRecording, rect: Rect, p: &Palette) -> (Vec<Rect>, Color32) {
    let mut h = Harness::builder()
        .with_size(vec2(400.0, 400.0))
        .build_ui(|ui| small.paint(ui, rect, p));
    h.step();
    let meshes = h.output().shapes.iter().filter_map(|s| match &s.shape {
        Shape::Mesh(m) => {
            let ink = m.vertices.iter().map(|v| v.color).max_by_key(|c| c.a());
            Some((m.calc_bounds().shrink(0.5), ink.unwrap()))
        }
        _ => None,
    });
    let (at, colours): (Vec<_>, Vec<_>) = meshes.unzip();
    (at, colours[0])
}

#[test]
fn lanes_share_the_height_and_stand_in_the_middle_of_more() {
    let p = palette();
    let mut small = read(eight(), 90).unwrap();
    let tight = Rect::from_min_size(pos2(20.0, 30.0), vec2(148.0, 44.0));
    let (at, _) = drawn(&mut small, tight, &p);
    assert_eq!(at.len(), 6);
    assert!(
        at.iter().all(|r| tight.expand(0.5).contains_rect(*r)),
        "{at:?}"
    );
    assert!(
        (at[0].top() - tight.top()).abs() < 1.0 && (at[5].bottom() - tight.bottom()).abs() < 1.0
    );
    let apart = at.windows(2).map(|two| two[1].top() - two[0].bottom());
    assert!(
        apart.clone().all(|a| (3.0..5.0).contains(&a)),
        "{:?}",
        apart.collect::<Vec<_>>()
    );

    // The same one again elsewhere, with room to spare.
    let roomy = Rect::from_min_size(pos2(100.0, 30.0), vec2(148.0, 300.0));
    let (at, _) = drawn(&mut small, roomy, &p);
    assert!(
        at.iter().all(|r| (29.5..=30.5).contains(&r.height())),
        "{at:?}"
    );
    let (over, under) = (at[0].top() - roomy.top(), roomy.bottom() - at[5].bottom());
    assert!(
        over > 40.0 && (over - under).abs() < 1.0,
        "{over} over, {under} under"
    );
    assert!(
        (at[0].left() - roomy.left()).abs() < 1.0 && (at[0].right() - roomy.right()).abs() < 1.0
    );
}

#[test]
fn it_is_drawn_anew_in_another_ink() {
    let mut small = read(eight(), 90).unwrap();
    let rect = Rect::from_min_size(pos2(20.0, 30.0), vec2(148.0, 44.0));
    let day = palette();
    let other = Palette {
        ink: Color32::from_rgb(200, 10, 10),
        ..day.clone()
    };
    let first = drawn(&mut small, rect, &day).1;
    let then = drawn(&mut small, rect, &other).1;
    assert_eq!((first, then), (day.ink, other.ink));
}
