# escapement-tickwave-format

This crate reads and writes `.tickwave` recordings. It has the writer a recorder streams a file
through, the readers, the checks, the repair of a file cut off before its end, the re-cutter, and
the parsing and checks of a recording's sidecar of annotations. It does no I/O of its own: you give
it a file's bytes, or take them from it.

Here a recorder writes two milliseconds of a 100 kHz clock, sampled at 1 MHz:

```rust
use escapement_tickwave_format::header::{
    Declaration, DeclaredChannel, DeclaredKind, SourceFormat, SourceHeader,
};
use escapement_tickwave_format::model::Ratio;
use escapement_tickwave_format::writer::{Finish, WriteOptions, Writer};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let rate = Ratio::integer(1_000_000).expect("a rate above 0");
    let clock = DeclaredChannel::new("CLK".into(), DeclaredKind::digital(false));
    let source = SourceHeader::new(SourceFormat::Other("my-recorder".into()), rate);
    let declaration = Declaration::new(rate, vec![clock], vec![source]);

    let mut writer = Writer::new(declaration, WriteOptions::default())?;
    // Channel 0's level flips every 5 ticks. A tick is 1 µs here.
    // `edge` takes one at a time.
    let ticks: Vec<i64> = (5..2_000).step_by(5).collect();
    writer.edges(0, &ticks)?;
    // A recorder takes the output as it goes, and writes it to its file.
    let mut file = writer.take_output();
    // The recording is 2,000 ticks long, and CLK's level is known to its end.
    file.extend(writer.finish(2_000, &[2_000], Finish::default())?.tail);
    println!("a recording of {} bytes", file.len());
    Ok(())
}
```

And this reads a recording's header, then one channel's edges:

```rust
use escapement_tickwave_format::decode::{BlockChannel, Index};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let file = std::fs::read("../../web/fixtures/identify-swd.tickwave")?;
    let index = Index::of_file(&file)?;

    let header = index.header();
    println!("{} ticks at {:?} a second", header.length, header.timebase);
    for channel in &header.channels {
        println!("{}", channel.name);
    }

    let mut edges = Vec::new();
    for block in index.channel_blocks(&file, 0)? {
        if let BlockChannel::Digital { edges: ticks, .. } = block.data {
            edges.extend(ticks);
        }
    }
    assert_eq!(edges.len(), 15_286);
    Ok(())
}
```

`Index::of_file` takes the whole file in memory. A reader with random access parses the end of the
file with `Footer::parse`, and reads only the index pages and blocks it wants. `Reader` takes a file
in order, from its first byte, whether or not it's finished.

## When to use the view crate instead

This crate gives you a file's blocks as the file holds them. To ask what a stretch of a recording
shows, use [`escapement-tickwave-view`](../view/README.md). It finds the blocks a window covers,
decodes and caches them, and answers with edges, samples, pixel columns and statistics. It works
out derived channels' samples too, and follows a recording that's still being written.

## Features

| Feature | Default | Adds |
| --- | --- | --- |
| `encode` | yes | the writer, the encoder, repair and re-cutting. It takes threads, so a decoder in the browser leaves it out. It turns on the next two |
| `annotations` | yes | a sidecar's checks, with its hand-written file given as JSON |
| `toml` | yes | the same checks, with the hand-written file given as TOML. It turns on `annotations` |
| `edit` | no | edits of a sidecar's hand-written file that keep its comments and layout. It turns on the two before it |

## The format

[FORMAT.md](../../FORMAT.md) specifies the recording format, and [ANNOTATIONS.md](../../ANNOTATIONS.md)
the sidecar. [`testdata/format`](../../testdata/format/README.md) has reference vectors for another
implementation of the format to check itself against.
