//! What the channels of a whole recording show under.

use std::sync::Arc;

use escapement_tickwave_format::encode::{Options, encode};
use escapement_tickwave_format::model::{
    Analog, Channel, ChannelData, Digital, Levels, Ratio, Recording, Samples, Shaping, Source,
    SourceFormat,
};
use escapement_tickwave_look::names;
use escapement_tickwave_view as view;

fn channel(name: &str, data: ChannelData, levels: Option<Levels>) -> Channel {
    Channel {
        name: name.into(),
        source_name: name.into(),
        source: 0,
        data,
        shaping: Shaping::default().with_levels(levels),
    }
}

fn digital() -> ChannelData {
    ChannelData::Digital(Digital {
        initial: false,
        end: 9,
        edges: Box::new([3].into_iter()),
        count: 1,
        gaps: vec![],
    })
}

/// One made from another by two levels isn't a wire of the dump, so the wires stay short beside it.
#[test]
fn a_digital_channel_made_here_leaves_the_wires_short() {
    let volts = [0.0, 0.0, 0.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0];
    let analog = ChannelData::Analog(Analog {
        unit: "V".into(),
        first: 0,
        phase: None,
        period: Ratio::ONE,
        count: volts.len() as u64,
        breaks: vec![],
        lost_before: 0,
        lost_after: 0,
        significant: None,
        samples: Samples::F32(Box::new(volts.into_iter())),
    });
    let levels = Levels {
        of: "top.i2c.scl".into(),
        low: "1".into(),
        high: "2".into(),
    };
    let rate = Ratio::integer(1000).unwrap();
    let recording = Recording {
        timebase: rate,
        length: 10,
        channels: vec![
            channel("top.i2c.scl", analog, None),
            channel("top.i2c.sda", digital(), None),
            channel("scl digital", digital(), Some(levels)),
        ],
        derived: vec![],
        sources: vec![Source::new(SourceFormat::Vcd, rate)],
    };
    let file = encode(recording, &Options::default()).unwrap();
    let read = view::Recording::open(Arc::new(file), view::Cache::new(1 << 20)).unwrap();
    assert_eq!(names::of(&read), ["scl", "sda", "scl digital"]);
}
