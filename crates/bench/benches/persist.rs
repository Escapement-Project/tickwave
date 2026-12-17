//! A persistence view's fold, as instructions and estimated cycles under Callgrind: the `Persist`
//! capture's 10,000 rises of a jittered clock, the clock itself and an analog channel ringing at
//! each edge folded around them, a line through its samples, into a fixed grid of 200 columns.
//! Cold from the recording just opened, so the fold decodes its blocks, and warm with them in its
//! cache. Then each kind of row alone, warm: the clock in 1,000 columns, its level lines about 240
//! columns long; the analog channel in 1,000 columns, a line through its 13 samples about each
//! rise; and over 1 µs in 200 columns, each column's least and greatest of its 253 samples. And
//! the decode worker's image of the first fold, 1,000 columns by 224 rows. And the egui viewer's
//! upload of a fold as it grows over the same grid (`shade_upload`): each trace's counts shaded,
//! the rows changed since the upload before found, and those set in its texture; the fold at
//! 8,192 occurrences, the upload before at 4,096. And a slice of the egui viewer's fold job, one
//! `Fold::step` of a set number of occurrences, warm, after the first 4,096 (`slice`): of D0 and A
//! over that grid, and over one of 2,000 columns by 800 rows, D0's row 32 high and A's 768; of
//! the clock alone as `row` folds it; of A alone in columns of their least and greatest; and of
//! A alone through a line. Then each of those under the budget the egui viewer's slices take,
//! 4,096 occurrences and `STEP_PIXELS` pixels (`*_budget`).
use std::hint::black_box;
use std::io;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use egui::{Color32, ColorImage, TextureHandle, TextureOptions};
use escapement_tickwave_bench::Capture;
use escapement_tickwave_decode_wasm::bytes::{Fetch, Held};
use escapement_tickwave_decode_wasm::persist::Persist;
use escapement_tickwave_view::format::annotations;
use escapement_tickwave_view::format::decode::Footer;
use escapement_tickwave_view::persistence::{
    Budget, Fold, Grid, Persistence, Progress, RowGrid, STEP_PIXELS, shades,
};
use escapement_tickwave_view::scale::ValueRange;
use escapement_tickwave_view::{Bytes, Cache, Recording};
use gungraun::prelude::*;
use gungraun::{Callgrind, FlamegraphConfig};

const DIR: &str = env!("CARGO_TARGET_TMPDIR");

/// The sidecar of one table around D0's rises, its traces and window `body` gives.
fn sidecar(id: &str, body: &str) -> String {
    format!(
        "format = \"tickwave-annotations/1.3\"\nrecording_id = \"{id}\"\n\n\
         [[persistence]]\nid = \"eye\"\nanchor = \"D0:rise\"\n{body}"
    )
}

const BOTH: &str =
    "around = \"-10ns..40ns\"\ntraces = [{ channel = \"D0\" }, { channel = \"A\" }]\n";

/// The recording, with the table `body` gives.
fn table_of(body: &str) -> (Recording, Persistence) {
    let bytes: Arc<dyn Bytes> = Arc::new(std::fs::read(Capture::Persist.path(DIR)).unwrap());
    let rec = Recording::open(bytes, Cache::new(256 << 20)).unwrap();
    let hand = sidecar(&rec.content_id().unwrap().to_string(), body);
    let rec = rec.with_sidecar(&hand, &[]).unwrap();
    let p = rec.persistences().unwrap().remove(0);
    (rec, p)
}

/// The recording, with a sidecar of one table: D0 and A around D0's rises, from −10 ns to 40 ns.
fn table() -> (Recording, Persistence) {
    table_of(BOTH)
}

/// D0's row 16 pixels high, A's 64 on 0 to 4 V.
fn grid() -> Grid {
    let a = ValueRange { lo: 0.0, hi: 4.0 };
    let rows = vec![
        RowGrid::new(0, 16, vec![]),
        RowGrid::new(16, 64, vec![Some(a)]),
    ];
    Grid::new(-10..40, 200, rows)
}

fn fold_into(rec: &Recording, p: &Persistence, grid: Grid) -> Fold {
    let mut fold = Fold::new(p, grid).unwrap();
    let cancel = AtomicBool::new(false);
    while fold
        .step(rec, Budget::occurrences(u64::MAX), &cancel)
        .unwrap()
        != Progress::Complete
    {}
    assert_eq!(fold.folded(0), 10_000);
    fold
}

fn folded(rec: &Recording, p: &Persistence) -> Fold {
    fold_into(rec, p, grid())
}

fn cold() -> (Recording, Persistence) {
    table()
}

/// `cold`'s, folded once, so its blocks are in the cache.
fn warm() -> (Recording, Persistence) {
    let (rec, p) = table();
    folded(&rec, &p);
    (rec, p)
}

#[library_benchmark]
#[bench::cold(setup = cold)]
#[bench::warm(setup = warm)]
fn fold((rec, p): (Recording, Persistence)) {
    black_box(folded(&rec, black_box(&p)));
}

/// One kind of row alone.
#[derive(Clone, Copy, Debug)]
enum Rows {
    /// D0 in 1,000 columns over −10 ns to 40 ns.
    Digital,
    /// A in 1,000 columns over −10 ns to 40 ns: a line through its samples.
    Line,
    /// A in 200 columns over −10 ns to 1 µs: each column's least and greatest sample.
    Columns,
}

impl Rows {
    fn body(self) -> &'static str {
        match self {
            Rows::Digital => "around = \"-10ns..40ns\"\ntraces = [{ channel = \"D0\" }]\n",
            Rows::Line => "around = \"-10ns..40ns\"\ntraces = [{ channel = \"A\" }]\n",
            Rows::Columns => "around = \"-10ns..1us\"\ntraces = [{ channel = \"A\" }]\n",
        }
    }

    fn grid(self) -> Grid {
        let a = ValueRange { lo: 0.0, hi: 4.0 };
        match self {
            Rows::Digital => Grid::new(-10..40, 1000, vec![RowGrid::new(0, 16, vec![])]),
            Rows::Line => Grid::new(-10..40, 1000, vec![RowGrid::new(0, 64, vec![Some(a)])]),
            Rows::Columns => Grid::new(-10..1000, 200, vec![RowGrid::new(0, 64, vec![Some(a)])]),
        }
    }
}

/// The table and grid `rows` gives, folded once, so its blocks are in the cache.
fn rows_warm(rows: Rows) -> (Rows, Recording, Persistence) {
    let (rec, p) = table_of(rows.body());
    fold_into(&rec, &p, rows.grid());
    (rows, rec, p)
}

#[library_benchmark]
#[bench::digital(args = (Rows::Digital,), setup = rows_warm)]
#[bench::line(args = (Rows::Line,), setup = rows_warm)]
#[bench::columns(args = (Rows::Columns,), setup = rows_warm)]
fn row((rows, rec, p): (Rows, Recording, Persistence)) {
    black_box(fold_into(&rec, black_box(&p), rows.grid()));
}

/// A file in memory, as the decode worker reads one.
struct Served(Vec<u8>);

impl Fetch for Served {
    fn fetch(&self, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        let at = offset as usize;
        (self.0.get(at..at + len).map(<[u8]>::to_vec)).ok_or(io::ErrorKind::UnexpectedEof.into())
    }
}

/// The decode worker's fold of D0 and A, folded to its end: D0's row 24 pixels high and A's 200,
/// in 1,000 columns.
fn imaged() -> Persist {
    let file = std::fs::read(Capture::Persist.path(DIR)).unwrap();
    let header = Footer::parse_file(&file).unwrap().header;
    let (tables, problems) =
        annotations::persistences(&sidecar(&header.content_id.to_string(), BOTH), &[], &header);
    assert!(problems.is_empty(), "{problems:?}");
    let table = serde_json::to_string(&tables[0]).unwrap();
    let grid = r#"{"window": [-10, 40], "columns": 1000, "rows": [{"top": 0, "height": 24},
        {"top": 24, "height": 200, "values": [[0, 4]]}]}"#;
    let looks = r#"[{"rgb": [10, 20, 30], "dash": null}, {"rgb": [200, 80, 20], "dash": [2, 1]}]"#;
    let size = file.len() as u64;
    let held = Arc::new(Held::new(size, Box::new(Served(file)), 256 << 20));
    let mut p = Persist::new(held, Cache::new(256 << 20), &table, grid, looks).unwrap();
    p.give("{}").unwrap();
    loop {
        let state = p.step(&mut || true).unwrap();
        if state["complete"] == true {
            break;
        }
        assert!(
            state["waiting"].is_null() && state["refused"].is_null(),
            "{state}"
        );
    }
    p
}

#[library_benchmark]
#[bench::folded(setup = imaged)]
fn image(p: Persist) {
    black_box(black_box(&p).image());
}

/// The fold of D0 and A over the decode worker's grid, and its textures as the egui viewer uploads
/// them: the shades each holds.
struct Uploads {
    ctx: egui::Context,
    rec: Recording,
    fold: Fold,
    columns: usize,
    dashes: Vec<Vec<f64>>,
    textures: Vec<Option<TextureHandle>>,
    uploaded: Vec<Vec<u8>>,
}

/// One upload, as the egui viewer's fold job makes it (`viewer::fold::upload`, which this follows):
/// each trace shaded, and its texture loaded whole the first time, else given the rows from the
/// first that changed to the last.
fn upload(u: &mut Uploads) {
    let columns = u.columns;
    let mut alpha = Vec::new();
    for k in 0..u.textures.len() {
        let counts = u.fold.counts(k);
        let height = counts.len() / columns;
        shades(counts, u.fold.folded(0), columns, &u.dashes[k], &mut alpha);
        let old = &u.uploaded[k];
        let image = |from: usize, to: usize| {
            let pixels = alpha[from * columns..to * columns]
                .iter()
                .map(|&a| Color32::from_white_alpha(a))
                .collect();
            ColorImage::new([columns, to - from], pixels)
        };
        match &mut u.textures[k] {
            Some(tex) if old.len() == alpha.len() => {
                let row = |y: usize| y * columns..(y + 1) * columns;
                let mut changed = (0..height).filter(|&y| alpha[row(y)] != old[row(y)]);
                let first = changed.next();
                if let (Some(a), Some(b)) = (first, changed.next_back().or(first)) {
                    tex.set_partial([0, a], image(a, b + 1), TextureOptions::NEAREST);
                }
            }
            texture => {
                let name = format!("fold trace {k}");
                let image = image(0, height);
                *texture = Some(u.ctx.load_texture(name, image, TextureOptions::NEAREST));
            }
        }
        std::mem::swap(&mut u.uploaded[k], &mut alpha);
    }
}

/// Folds `n` occurrences more.
fn fold_on(u: &mut Uploads, n: u64) {
    let cancel = AtomicBool::new(false);
    let to = u.fold.folded(0) + n;
    while u.fold.folded(0) < to {
        u.fold
            .step(&u.rec, Budget::occurrences(to - u.fold.folded(0)), &cancel)
            .unwrap();
    }
}

/// The fold at 4,096 occurrences uploaded, then at 8,192 for the upload the bench counts.
fn uploading() -> Uploads {
    let (rec, p) = table();
    let fold = Fold::new(&p, screen(1000, 24, 200)).unwrap();
    let mut u = Uploads {
        ctx: egui::Context::default(),
        rec,
        fold,
        columns: 1000,
        dashes: vec![vec![], vec![2.0, 1.0]],
        textures: vec![None, None],
        uploaded: vec![Vec::new(), Vec::new()],
    };
    fold_on(&mut u, 4096);
    upload(&mut u);
    fold_on(&mut u, 4096);
    assert_eq!(u.fold.folded(0), 8192);
    u
}

#[library_benchmark]
#[bench::growing(setup = uploading)]
fn shade_upload(mut u: Uploads) -> Uploads {
    upload(black_box(&mut u));
    u
}

/// D0's row `digital` pixels high and A's `analog` on 0 to 4 V, in `columns`.
fn screen(columns: u32, digital: u32, analog: u32) -> Grid {
    let a = ValueRange { lo: 0.0, hi: 4.0 };
    let rows = vec![
        RowGrid::new(0, digital, vec![]),
        RowGrid::new(digital, analog, vec![Some(a)]),
    ];
    Grid::new(-10..40, columns, rows)
}

/// What a slice folds: D0 and A over a grid, or one kind of row alone over its own.
#[derive(Clone, Debug)]
enum Sliced {
    Both(Grid),
    Alone(Rows),
}

/// A slice's budget, and how many occurrences it folds where that is set: all it may.
type Slicing = (Budget, Option<u64>);

/// `what`'s fold, warm, its first 4,096 occurrences in; and the slice's budget.
fn sliced((what, slicing): (Sliced, Slicing)) -> (Recording, Fold, Slicing) {
    let (body, grid) = match what {
        Sliced::Both(grid) => (BOTH, grid),
        Sliced::Alone(rows) => (rows.body(), rows.grid()),
    };
    let (rec, p) = table_of(body);
    fold_into(&rec, &p, grid.clone());
    let mut fold = Fold::new(&p, grid).unwrap();
    let cancel = AtomicBool::new(false);
    while fold.folded(0) < 4096 {
        fold.step(&rec, Budget::occurrences(4096 - fold.folded(0)), &cancel)
            .unwrap();
    }
    (rec, fold, slicing)
}

/// D0 and A over the decode worker's grid.
fn small() -> Sliced {
    Sliced::Both(screen(1000, 24, 200))
}

/// D0 and A over 2,000 columns by 800 rows.
fn large() -> Sliced {
    Sliced::Both(screen(2000, 32, 768))
}

/// At most `n` occurrences, which the slice folds.
fn n(n: u64) -> Slicing {
    (Budget::occurrences(n), Some(n))
}

/// The egui viewer's slice, folding as many as its pixels hold.
fn slice_budget() -> Slicing {
    (Budget::occurrences(4096).pixels(STEP_PIXELS), None)
}

#[library_benchmark]
#[bench::small_16(args = ((small(), n(16)),), setup = sliced)]
#[bench::small_64(args = ((small(), n(64)),), setup = sliced)]
#[bench::small_256(args = ((small(), n(256)),), setup = sliced)]
#[bench::small_4096(args = ((small(), n(4096)),), setup = sliced)]
#[bench::large_16(args = ((large(), n(16)),), setup = sliced)]
#[bench::large_256(args = ((large(), n(256)),), setup = sliced)]
#[bench::large_4096(args = ((large(), n(4096)),), setup = sliced)]
#[bench::digital_64(args = ((Sliced::Alone(Rows::Digital), n(64)),), setup = sliced)]
#[bench::digital_4096(args = ((Sliced::Alone(Rows::Digital), n(4096)),), setup = sliced)]
#[bench::columns_16(args = ((Sliced::Alone(Rows::Columns), n(16)),), setup = sliced)]
#[bench::columns_256(args = ((Sliced::Alone(Rows::Columns), n(256)),), setup = sliced)]
#[bench::line_16(args = ((Sliced::Alone(Rows::Line), n(16)),), setup = sliced)]
#[bench::line_256(args = ((Sliced::Alone(Rows::Line), n(256)),), setup = sliced)]
#[bench::small_budget(args = ((small(), slice_budget()),), setup = sliced)]
#[bench::large_budget(args = ((large(), slice_budget()),), setup = sliced)]
#[bench::digital_budget(args = ((Sliced::Alone(Rows::Digital), slice_budget()),), setup = sliced)]
#[bench::columns_budget(args = ((Sliced::Alone(Rows::Columns), slice_budget()),), setup = sliced)]
#[bench::line_budget(args = ((Sliced::Alone(Rows::Line), slice_budget()),), setup = sliced)]
fn slice((rec, mut fold, (budget, folds)): (Recording, Fold, Slicing)) -> Fold {
    let cancel = AtomicBool::new(false);
    let stepped = fold.step(&rec, black_box(budget), &cancel).unwrap();
    match folds {
        Some(n) => assert_eq!(stepped, Progress::Folded(n)),
        None => assert!(
            matches!(stepped, Progress::Folded(n) if n > 0),
            "{stepped:?}"
        ),
    }
    fold
}

library_benchmark_group!(
    name = persist_group,
    benchmarks = [fold, row, image, shade_upload, slice]
);

// A flamegraph of each bench beside its Callgrind output, under target/gungraun/.
main!(
    config = LibraryBenchmarkConfig::default()
        .tool(Callgrind::default().flamegraph(FlamegraphConfig::default())),
    library_benchmark_groups = persist_group
);
