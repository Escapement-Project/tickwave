//! Serial flash on synthetic SPI buses: what's expected is what the controller and the flash were told
//! to send, by the W25Q128JV's document, revision F. No capture of a real flash is among them.

mod common;

use common::spi_wire::{Bus, CS, past};
use common::*;
use escapement_tickwave_decode::{
    AnalysisId, Host, InputSpec, Item, KindId, Setting, Source, Tick,
};
use escapement_tickwave_decoders::{
    flash::{self, *},
    spi,
};

const US: Tick = 1_000;

/// SPI as it comes on `source`, reading flash's commands, and the flash on it.
fn host(source: impl Source + 'static, settings: &[(&str, Setting)]) -> (Host, AnalysisId) {
    let mut h = Host::default();
    let commands = [("together", Setting::Name("flash commands".into()))];
    let s = add(&mut h, "spi", spi::factory(), wire(source, None), &commands);
    let f = add(
        &mut h,
        "flash",
        flash::factory(),
        InputSpec::Upstream(s),
        settings,
    );
    (h, f)
}

fn read(source: impl Source + 'static, settings: &[(&str, Setting)]) -> Vec<Item> {
    let (mut h, a) = host(source, settings);
    h.run_until(|_| false).unwrap();
    assert_eq!(h.stopped(a), None);
    assert_eq!(h.left_open(a).1, 0);
    fits_its_rows(&h, a);
    let mut items: Vec<Item> = h.store(a).items().values().cloned().collect();
    items.sort_by_key(|i| (i.start, i.id));
    items
}

/// The items of `kinds` as a view heads them.
fn said(items: &[Item], kinds: &[KindId]) -> Vec<String> {
    let schema = flash::schema();
    (items.iter().filter(|i| kinds.contains(&i.id.kind)))
        .map(|i| schema.heading(i))
        .collect()
}

/// A flash on one line each way.
struct Flash(Bus);

impl Flash {
    fn new() -> Self {
        Self(Bus::new(0, 1_000, 50))
    }

    /// A transaction that sends `out`, and is answered `back` after it.
    fn sends(&mut self, out: &[u8], back: &[u8]) -> &mut Self {
        self.0.select();
        self.0.bytes(out);
        for &b in back {
            self.0.byte(0, b);
        }
        self.0.release();
        self
    }

    fn waits(&mut self, ticks: Tick) -> &mut Self {
        self.0.wait(ticks);
        self
    }

    fn wires(&self, lines: u8) -> Without {
        Without {
            wires: self.0.wires(500),
            ports: past(lines),
        }
    }

    fn read(&self) -> Vec<Item> {
        read(self.wires(2), &[])
    }
}

const NOTES: [KindId; 4] = [NOT_ENABLED, WRONG_END, WHILE_BUSY, WRAPPED];

#[test]
fn an_erase_a_program_and_a_read_say_what_they_are() {
    let mut f = Flash::new();
    f.sends(&[0x9F], &[0xEF, 0x40, 0x18])
        .sends(&[0x06], &[])
        .sends(&[0x20, 0x01, 0x20, 0x00], &[])
        .waits(40 * US)
        .sends(&[0x05], &[0x03])
        .waits(4 * US)
        .sends(&[0x05], &[0x03, 0x00])
        .sends(&[0x06], &[])
        .sends(
            &[&[0x02, 0x01, 0x20, 0x00][..], b"Hello, flash"].concat(),
            &[],
        )
        .sends(&[0x05], &[0x00])
        .sends(&[0x03, 0x01, 0x20, 0x00], b"Hello, flash")
        .sends(
            &[0x0B, 0x01, 0x20, 0x07, 0x00],
            &[0x66, 0x6C, 0x61, 0x73, 0x68],
        );
    let items = f.read();
    assert_eq!(
        said(&items, &[COMMAND]),
        [
            "Read JEDEC ID, 3 bytes: 0xEF 0x40 0x18",
            "Write Enable",
            "Erase 4 KiB 0x012000",
            "Read Status: 0x03, busy",
            "Read Status: 0x00, ready",
            "Write Enable",
            "Page Program 0x012000, 12 bytes: 0x48 0x65 0x6C 0x6C 0x6F 0x2C 0x20 0x66 …",
            "Read Status: 0x00, ready",
            "Read 0x012000, 12 bytes: 0x48 0x65 0x6C 0x6C 0x6F 0x2C 0x20 0x66 …",
            "Fast Read 0x012007, 5 bytes: 0x66 0x6C 0x61 0x73 0x68",
        ]
    );
    assert_eq!(said(&items, &NOTES), [""; 0]);
}

/// Its select ends at 6,150 ns, and the statuses that follow end 40 µs and 45 µs later.
#[test]
fn how_long_it_is_busy_lies_between_the_last_status_that_says_so_and_the_first_that_doesnt() {
    let mut f = Flash::new();
    f.sends(&[0x06], &[])
        .sends(&[0x20, 0, 0x10, 0], &[])
        .waits(40 * US);
    f.sends(&[0x05], &[0x03])
        .waits(4 * US)
        .sends(&[0x05], &[0x00]);
    assert_eq!(said(&f.read(), &[BUSY]), ["Busy 41.75 µs to 47.5 µs"]);

    // Asked once, when it's done already.
    let mut f = Flash::new();
    f.sends(&[0x06], &[])
        .sends(&[0x20, 0, 0x10, 0], &[])
        .waits(40 * US);
    f.sends(&[0x05], &[0x00]);
    assert_eq!(said(&f.read(), &[BUSY]), ["Busy at most 41.75 µs"]);

    // Never asked: it may be done or not as the next command comes.
    let mut f = Flash::new();
    f.sends(&[0x06], &[])
        .sends(&[0x20, 0, 0x10, 0], &[])
        .waits(40 * US);
    f.sends(&[0x03, 0, 0x10, 0], &[0xFF]);
    let items = f.read();
    let busy = items.iter().find(|i| i.id.kind == BUSY).unwrap();
    assert_eq!(
        busy.status,
        Some(escapement_tickwave_decode::Status::Incomplete(NEVER_ASKED))
    );
    assert_eq!(said(&items, &[BUSY]), ["Busy"]);
    assert_eq!(said(&items, &NOTES), [""; 0]);
}

/// With no select captured, SPI takes a pause for its end.
#[test]
fn without_the_select_a_command_ends_at_a_pause() {
    let mut f = Flash::new();
    for (out, back) in [
        (&[0x06][..], &[][..]),
        (&[0x20, 0, 0x10, 0], &[]),
        (&[0x05], &[0x03]),
        (&[0x05], &[0x00]),
    ] {
        f.sends(out, back).waits(5 * US);
    }
    let mut wires = f.wires(2);
    wires.ports.push(CS as u8);
    let items = read(wires, &[]);
    assert_eq!(
        said(&items, &[COMMAND]),
        [
            "Write Enable",
            "Erase 4 KiB 0x001000",
            "Read Status: 0x03, busy",
            "Read Status: 0x00, ready",
        ]
    );
    assert_eq!(said(&items, &[BUSY]).len(), 1);
    assert!(said(&items, &NOTES).is_empty());
}

#[test]
fn a_command_that_the_flash_ignores_says_why() {
    let program = [&[0x02, 0, 1, 0][..], &[1, 2, 3]].concat();
    // The first may have had its Write Enable before the recording. The second has none.
    let mut f = Flash::new();
    f.sends(&program, &[])
        .sends(&[0x05], &[0x00])
        .sends(&program, &[]);
    assert_eq!(
        said(&f.read(), &NOTES),
        ["Ignored: no Write Enable before it"]
    );

    // Its select ends three bits into a byte.
    let mut f = Flash::new();
    f.sends(&[0x06], &[]);
    f.0.select();
    f.0.bytes(&program);
    f.0.part(8, 0..3, 0xA0, 0);
    f.0.release();
    f.sends(&program, &[]);
    let items = f.read();
    assert_eq!(
        said(&items, &NOTES),
        ["Ignored: its select doesn't end with its last byte"]
    );
    // It's still enabled for the one after.
    assert_eq!(said(&items, &[BUSY]).len(), 1);

    // A read while the last status said busy.
    let mut f = Flash::new();
    f.sends(&[0x06], &[])
        .sends(&[0xC7], &[])
        .sends(&[0x05], &[0x03]);
    f.sends(&[0x03, 0, 0, 0], &[0xFF, 0xFF])
        .sends(&[0x05], &[0x03, 0x00]);
    f.sends(&[0x03, 0, 0, 0], &[0xFF, 0xFF]);
    assert_eq!(
        said(&f.read(), &NOTES),
        ["Sent though the last status said busy"]
    );

    // A driver that waits, and never asks whether it's done.
    let mut f = Flash::new();
    for _ in 0..2 {
        f.sends(&[0x06], &[]).sends(&program, &[]).waits(5_000 * US);
    }
    assert!(said(&f.read(), &NOTES).is_empty());
}

#[test]
fn a_program_past_its_pages_end_says_by_how_much() {
    for (at, n, past) in [
        (0xF0, 16, None),
        (
            0xF0,
            28,
            Some("Past the page's end by 12, written from its start"),
        ),
    ] {
        let mut f = Flash::new();
        f.sends(&[0x06], &[])
            .sends(&[&[0x02, 0, 0, at][..], &vec![7; n]].concat(), &[]);
        assert_eq!(
            said(&f.read(), &NOTES),
            past.into_iter().collect::<Vec<_>>()
        );
    }
}

#[test]
fn an_address_has_four_bytes_where_the_flash_was_set_so() {
    let enters = |f: &mut Flash| {
        f.sends(&[0x03, 0, 0, 1], &[9]).sends(&[0xB7], &[]);
        f.sends(&[0x03, 1, 0, 0, 1], &[9])
            .sends(&[0xE9], &[])
            .sends(&[0x03, 0, 0, 1], &[9]);
    };
    let mut f = Flash::new();
    enters(&mut f);
    assert_eq!(
        said(&f.read(), &[COMMAND]),
        [
            "Read 0x000001, 1 byte: 0x09",
            "Enter 4-byte addresses",
            "Read 0x01000001, 1 byte: 0x09",
            "Exit 4-byte addresses",
            "Read 0x000001, 1 byte: 0x09"
        ]
    );
    // Set before the recording began, which an erase shows.
    let mut f = Flash::new();
    f.sends(&[0x20, 1, 0, 0x10, 0], &[])
        .sends(&[0x03, 1, 0, 0, 1], &[9]);
    assert_eq!(
        said(&f.read(), &[COMMAND]),
        ["Erase 4 KiB 0x01001000", "Read 0x01000001, 1 byte: 0x09"]
    );
}

#[test]
fn a_command_of_two_names_goes_by_what_follows_it() {
    let mut f = Flash::new();
    f.sends(&[0xAB], &[])
        .sends(&[0xAB, 0, 0, 0], &[0x17])
        .sends(&[0x35], &[0x02])
        .sends(&[0x35], &[]);
    f.sends(&[0x5F, 1], &[2]);
    assert_eq!(
        said(&f.read(), &[COMMAND]),
        [
            "Release Power-down",
            "Read Device ID 0x000000, 1 byte: 0x17",
            "Read Status 2, 1 byte: 0x02",
            "Enter four-line mode",
            "Command 0x5F, 2 bytes"
        ]
    );
}

/// A Fast Read Quad I/O (8.2.11): the address, 0xF0 and four dummy clocks on four lines.
#[test]
fn a_read_on_four_lines_leaves_out_its_mode_and_dummy_clocks() {
    let mut f = Flash::new();
    f.0.select();
    f.0.bytes(&[0xEB]);
    for b in [0x01, 0x20, 0x00, 0xF0, 0xFF, 0xFF] {
        f.0.wide(4, b, false);
    }
    for b in *b"flash" {
        f.0.wide(4, b, true);
    }
    f.0.release();
    let items = read(f.wires(4), &[]);
    assert_eq!(
        said(&items, &[COMMAND]),
        ["Quad I/O Read 0x012000, 5 bytes: 0x66 0x6C 0x61 0x73 0x68"]
    );
    assert_eq!(
        said(&items, &[ADDRESS, MODE, DUMMY, DATA]),
        [
            "address 0x012000",
            "mode 0xF0",
            "dummy clocks",
            "0x012000: \"flash\""
        ]
    );
}
