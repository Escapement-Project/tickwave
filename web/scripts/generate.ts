// Writes the files the tests and the dev page generate rather than commit. Run from web/:
//
//   node scripts/generate.ts
//
// - fixtures/identify-swd.swd.jsonl: the SWD decoder's annotations of the committed recording,
//   carrying its recording_id, which the committed TOML sidecar includes.
// - fixtures/identify-swd.bundle.tickwave: the recording with its sidecar bundled in,
//   fixtures/roles.bundle.tickwave with roles.annotations.toml's, fixtures/overlaid.bundle.tickwave,
//   the synthetic rails of fixtures/overlaid.tickwave with overlaid.annotations.toml's overlays,
//   fixtures/later.bundle.tickwave with its sidecar as a later minor version would write it, a
//   table this version doesn't know added, and fixtures/later-lines.bundle.tickwave with its
//   generator's file as one would write it, a key this version doesn't know in every line, and
//   fixtures/decoding.bundle.tickwave with a 1.1 sidecar of a `[[decode]]` table and an alias of a
//   decoded item, where the converter (target/release/tickwave) has been built.
// - fixtures/swd-long.tickwave: 48 ms of synthetic SWD at 4 MHz, 2,000 pairs of MEM-AP reads
//   through DRW, in blocks of 4 KiB decoded: a recording whose blocks lie past the 32 KiB a
//   reader reads first, written by the converter from a VCD; fixtures/swd-long.bundle.tickwave,
//   it with a sidecar of an SWD `[[decode]]` table bundled; and fixtures/swd-long-aliases.bundle.tickwave,
//   that sidecar with aliases of decoded items added: one a turnaround of 2 loses, and two no
//   decode holds, at the recording's start and near its end.
// - fixtures/sessions.bundle.tickwave: the SWD recording with a 1.1 sidecar of SWD and its
//   sessions' `[[decode]]` tables and an alias of a session's transfer.
// - fixtures/uart.tickwave: a UART's two directions at 115,200 baud, two lines of text on TX and an
//   answer on RX with one framing error in it, written by the converter from a VCD.
// - fixtures/i2c.tickwave: an I2C bus at 400 kHz, a memory's text read, a sensor that holds the
//   clock, an address nobody answers and a byte refused, written by the converter from a VCD.
// - fixtures/naks.tickwave: an I2C controller asking a hundred times for a device that isn't there,
//   and beside it a UART's line with one byte of wrong parity, written by the converter from a VCD.
// - fixtures/spi.tickwave: an SPI flash on four data lines at 10 MHz: its ID, text read on one line
//   and on four, and a byte cut short. fixtures/octal.tickwave: one on eight. Written by the
//   converter from VCDs, their data lines named IO0 and on.
// - fixtures/persistence.bundle.tickwave: swd-long with a 1.3 sidecar of an SWD `[[decode]]` table
//   and three persistence views: both lines about each SWCLK rise, SWCLK about each SWDIO edge, and
//   SWDIO about each decoded transfer. fixtures/persistence-analog.bundle.tickwave, the overlaid
//   rails with overlaid.annotations.toml's sidecar as 1.3 and two more: the rails and EN about EN's
//   rise on one scale, and the load's current and power about an annotation's kind, each on its own.
// - fixtures/decoding.record.tickwave, fixtures/swd-long.record.tickwave, fixtures/swd-long-aliases.record.tickwave,
//   fixtures/sessions.record.tickwave, fixtures/jtag-dap.record.tickwave and
//   fixtures/cjtag.record.tickwave: decode records written in by `tickwave decode --record`, of
//   the bundles' own tables, and of the decoders' synthetic JTAG and cJTAG fixtures with the recipes
//   beside them (fixtures/<name>.recipe.toml), where the converter has been built.
// - fixtures/swd-longer.record.tickwave: 384 ms as swd-long has them, 16,000 pairs, with a decode
//   record: 2.9 MB, which a find in the List fetches in several pieces.
// - fixtures/render-energy.svg, fixtures/render-swd.svg and fixtures/render-persistence.svg,
//   `tickwave render`'s SVGs of the synthetic energy capture, of the decoders' SWD fixture decoded
//   and of a persistence view of the committed SWD recording, and beside each its PNG by day and by
//   night (<name>-day.png, <name>-night.png), where the converter has been built.

import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const web = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const run = (cmd: string, args: string[]) => execFileSync(cmd, args, { cwd: web, stdio: ["ignore", "inherit", "inherit"] });

run(process.execPath, ["scripts/swd-annotations.ts", "fixtures/identify-swd.tickwave", "--out", "fixtures/identify-swd.swd.jsonl"]);
console.log("fixtures/identify-swd.swd.jsonl");

const cli = resolve(web, "../target/release/tickwave");
for (const f of ["identify-swd", "roles", "overlaid", "later", "later-lines", "decoding", "swd-long", "swd-long-aliases", "sessions", "persistence", "persistence-analog"]) rmSync(resolve(web, `fixtures/${f}.bundle.tickwave`), { force: true });
for (const f of ["decoding", "swd-long", "swd-long-aliases", "swd-longer", "sessions", "jtag-dap", "cjtag"]) rmSync(resolve(web, `fixtures/${f}.record.tickwave`), { force: true });
for (const f of ["swd-long", "uart", "i2c", "naks", "spi", "octal"]) rmSync(resolve(web, `fixtures/${f}.tickwave`), { force: true });
for (const f of ["render-energy", "render-swd", "render-persistence"]) for (const end of [".svg", "-day.png", "-night.png"]) rmSync(resolve(web, `fixtures/${f}${end}`), { force: true });
if (!existsSync(cli)) console.log(`no ${cli}: the bundle test will skip`);
else {
  // A converter older than the sidecar's fields refuses it; that skips the bundle test, loudly,
  // rather than failing every other test.
  try {
    run(cli, ["bundle", "fixtures/identify-swd.tickwave", "--sidecar", "fixtures/identify-swd.annotations.toml", "-o", "fixtures/identify-swd.bundle.tickwave"]);
    console.log("fixtures/identify-swd.bundle.tickwave");
    // A third role, stored looks and a stored view, as a downloaded copy carries them.
    run(cli, ["bundle", "fixtures/identify-swd.tickwave", "--sidecar", "fixtures/roles.annotations.toml", "-o", "fixtures/roles.bundle.tickwave"]);
    console.log("fixtures/roles.bundle.tickwave");
    run(cli, ["bundle", "fixtures/overlaid.tickwave", "--sidecar", "fixtures/overlaid.annotations.toml", "-o", "fixtures/overlaid.bundle.tickwave"]);
    console.log("fixtures/overlaid.bundle.tickwave");
    // The sidecar, and the file it includes, beside each other where nothing is committed.
    const later = mkdtempSync(resolve(tmpdir(), "tickwave-later-"));
    try {
      const toml = readFileSync(resolve(web, "fixtures/identify-swd.annotations.toml"), "utf8").replace('format = "tickwave-annotations/1"', 'format = "tickwave-annotations/1.9"');
      writeFileSync(resolve(later, "identify-swd.annotations.toml"), `${toml}\n[[chart]]\nid = "swd"\n`);
      copyFileSync(resolve(web, "fixtures/identify-swd.swd.jsonl"), resolve(later, "identify-swd.swd.jsonl"));
      run(cli, ["bundle", "fixtures/identify-swd.tickwave", "--sidecar", resolve(later, "identify-swd.annotations.toml"), "-o", "fixtures/later.bundle.tickwave"]);
      console.log("fixtures/later.bundle.tickwave");
      const [head, ...lines] = readFileSync(resolve(web, "fixtures/identify-swd.swd.jsonl"), "utf8")
        .split("\n")
        .filter((l) => l.trim() !== "")
        .map((l) => JSON.parse(l) as Record<string, unknown>);
      const jsonl = [{ ...head, format: "tickwave-annotations/1.9" }, ...lines.map((l) => ({ ...l, confidence: "0.9" }))];
      copyFileSync(resolve(web, "fixtures/identify-swd.annotations.toml"), resolve(later, "identify-swd.annotations.toml"));
      writeFileSync(resolve(later, "identify-swd.swd.jsonl"), jsonl.map((l) => `${JSON.stringify(l)}\n`).join(""));
      run(cli, ["bundle", "fixtures/identify-swd.tickwave", "--sidecar", resolve(later, "identify-swd.annotations.toml"), "-o", "fixtures/later-lines.bundle.tickwave"]);
      console.log("fixtures/later-lines.bundle.tickwave");
      const decoding =
        toml.replace('format = "tickwave-annotations/1.9"', 'format = "tickwave-annotations/1.1"') +
        '\n[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n' +
        '\n[[annotation]]\nid = "first-read"\nref = "wire/transfer/377095057"\nlabel = "The first read"\n';
      writeFileSync(resolve(later, "identify-swd.annotations.toml"), decoding);
      copyFileSync(resolve(web, "fixtures/identify-swd.swd.jsonl"), resolve(later, "identify-swd.swd.jsonl"));
      run(cli, ["bundle", "fixtures/identify-swd.tickwave", "--sidecar", resolve(later, "identify-swd.annotations.toml"), "-o", "fixtures/decoding.bundle.tickwave"]);
      console.log("fixtures/decoding.bundle.tickwave");
      const rails = readFileSync(resolve(web, "fixtures/overlaid.annotations.toml"), "utf8").replace('format = "tickwave-annotations/1.2"', 'format = "tickwave-annotations/1.3"');
      writeFileSync(
        resolve(later, "overlaid.annotations.toml"),
        `${rails}\n[[annotation]]\nid = "load"\nstart = "10 ms"\nkind = "load"\nlabel = "The load switches on"\n\n` +
          '[[persistence]]\nid = "rails"\nanchor = "EN:rise"\naround = "-5ms..10ms"\nscale = "shared"\n' +
          'traces = [{ channel = "V5" }, { channel = "V3" }, { channel = "EN" }, { channel = "V1" }]\n\n' +
          '[[persistence]]\nid = "load"\nlabel = "The load"\nanchor = "#load"\naround = "-2ms..8ms"\nscale = "own"\n' +
          'traces = [{ channel = "I", series = "verge" }, { channel = "P" }]\n',
      );
      run(cli, ["bundle", "fixtures/overlaid.tickwave", "--sidecar", resolve(later, "overlaid.annotations.toml"), "-o", "fixtures/persistence-analog.bundle.tickwave"]);
      console.log("fixtures/persistence-analog.bundle.tickwave");
    } finally {
      rmSync(later, { recursive: true, force: true });
    }
  } catch {
    console.log(`${cli} refused the sidecar (see above): the bundle test will skip`);
  }
  try {
    // The VCD in a folder of its own, the sidecars of swd-long beside it, and the sessions'
    // sidecar in a folder of its own: gone however the steps end.
    const vcd = mkdtempSync(resolve(tmpdir(), "tickwave-swd-"));
    const sessions = mkdtempSync(resolve(tmpdir(), "tickwave-sessions-"));
    try {
      writeFileSync(resolve(vcd, "swd.vcd"), swdVcd(2000));
      run(cli, ["convert", "vcd", resolve(vcd, "swd.vcd"), "-o", "fixtures/swd-long.tickwave", "--channel", "top.SWCLK=SWCLK", "--channel", "top.SWDIO=SWDIO", "--block-kib", "4", "--level", "3"]);
      console.log("fixtures/swd-long.tickwave");
      const id = /blake3:[0-9a-f]{64}/.exec(execFileSync(cli, ["info", "fixtures/swd-long.tickwave"], { cwd: web, encoding: "utf8" }))![0];
      writeFileSync(
        resolve(vcd + ".toml"),
        `format = "tickwave-annotations/1.1"\nrecording = "swd-long.tickwave"\nrecording_id = "${id}"\n\n[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n`,
      );
      run(cli, ["bundle", "fixtures/swd-long.tickwave", "--sidecar", vcd + ".toml", "-o", "fixtures/swd-long.bundle.tickwave"]);
      console.log("fixtures/swd-long.bundle.tickwave");
      run(cli, ["decode", "fixtures/swd-long.bundle.tickwave", "--record", "-o", "fixtures/swd-long.record.tickwave"]);
      console.log("fixtures/swd-long.record.tickwave");
      // Aliases of its decoded items: the last transfer a turnaround of 2 doesn't decode, and items
      // no decode holds, at its start and a tick past that transfer's anchor.
      const wire = '[[decode]]\nid = "wire"\ndecoder = "swd"\nversion = 1\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n';
      const transfers = (args: string[]) =>
        execFileSync(cli, ["decode", ...args, "--kinds", "transfer", "--json"], { cwd: web, encoding: "utf8", maxBuffer: 1 << 26 })
          .trim()
          .split("\n")
          .map((l) => (JSON.parse(l) as { citation: string }).citation);
      writeFileSync(resolve(vcd + ".toml"), `${wire}settings = { turnaround = 2 }\n`);
      const kept = new Set(transfers(["fixtures/swd-long.tickwave", "--recipe", vcd + ".toml"]));
      const late = transfers(["fixtures/swd-long.bundle.tickwave"]).findLast((c) => !kept.has(c))!;
      writeFileSync(
        resolve(vcd + ".toml"),
        `format = "tickwave-annotations/1.1"\nrecording = "swd-long.tickwave"\nrecording_id = "${id}"\n\n${wire}\n` +
          `[[annotation]]\nid = "late-read"\nref = "${late}"\nlabel = "A late read"\n\n[[annotation]]\nid = "no-item"\nref = "wire/transfer/1"\nlabel = "No such item"\n` +
          `\n[[annotation]]\nid = "late-none"\nref = "wire/transfer/${Number(late.split("/")[2]) + 1}"\nlabel = "No item late"\n`,
      );
      run(cli, ["bundle", "fixtures/swd-long.tickwave", "--sidecar", vcd + ".toml", "-o", "fixtures/swd-long-aliases.bundle.tickwave"]);
      console.log("fixtures/swd-long-aliases.bundle.tickwave");
      run(cli, ["decode", "fixtures/swd-long-aliases.bundle.tickwave", "--record", "-o", "fixtures/swd-long-aliases.record.tickwave"]);
      console.log("fixtures/swd-long-aliases.record.tickwave");
      writeFileSync(
        resolve(vcd + ".toml"),
        `format = "tickwave-annotations/1.3"\nrecording = "swd-long.tickwave"\nrecording_id = "${id}"\n\n${wire}\n` +
          '[[persistence]]\nid = "clock"\nlabel = "Both lines about each SWCLK rise"\nanchor = "SWCLK:rise"\naround = "-300ns..600ns"\n' +
          'traces = [{ channel = "SWCLK" }, { channel = "SWDIO" }]\n\n' +
          '[[persistence]]\nid = "data"\nanchor = "SWDIO:edge"\naround = "-300ns..300ns"\ntraces = [{ channel = "SWCLK" }]\n\n' +
          '[[persistence]]\nid = "transfers"\nanchor = "wire/transfer"\naround = "-1us..12us"\ntraces = [{ channel = "SWDIO" }]\n',
      );
      run(cli, ["bundle", "fixtures/swd-long.tickwave", "--sidecar", vcd + ".toml", "-o", "fixtures/persistence.bundle.tickwave"]);
      console.log("fixtures/persistence.bundle.tickwave");
      writeFileSync(resolve(vcd, "longer.vcd"), swdVcd(16_000));
      run(cli, ["convert", "vcd", resolve(vcd, "longer.vcd"), "-o", resolve(vcd, "swd-longer.tickwave"), "--channel", "top.SWCLK=SWCLK", "--channel", "top.SWDIO=SWDIO", "--block-kib", "16", "--level", "3"]);
      const longer = /blake3:[0-9a-f]{64}/.exec(execFileSync(cli, ["info", resolve(vcd, "swd-longer.tickwave")], { encoding: "utf8" }))![0];
      writeFileSync(resolve(vcd + ".toml"), `format = "tickwave-annotations/1.1"\nrecording = "swd-longer.tickwave"\nrecording_id = "${longer}"\n\n${wire}`);
      run(cli, ["bundle", resolve(vcd, "swd-longer.tickwave"), "--sidecar", vcd + ".toml", "-o", resolve(vcd, "swd-longer.bundle.tickwave")]);
      run(cli, ["decode", resolve(vcd, "swd-longer.bundle.tickwave"), "--record", "-o", "fixtures/swd-longer.record.tickwave"]);
      console.log("fixtures/swd-longer.record.tickwave");
      run(cli, ["decode", "fixtures/decoding.bundle.tickwave", "--record", "-o", "fixtures/decoding.record.tickwave"]);
      console.log("fixtures/decoding.record.tickwave");
      // SWD and its sessions, one chain the record holds whole, and a transfer of the session.
      const swdId = /blake3:[0-9a-f]{64}/.exec(execFileSync(cli, ["info", "fixtures/identify-swd.tickwave"], { cwd: web, encoding: "utf8" }))![0];
      writeFileSync(
        resolve(sessions, "identify-swd.annotations.toml"),
        `format = "tickwave-annotations/1.1"\nrecording = "identify-swd.tickwave"\nrecording_id = "${swdId}"\n\n` +
          '[[decode]]\nid = "swd"\ndecoder = "swd"\nversion = 1\nlabel = "SWD"\ninputs = { SWCLK = "SWCLK", SWDIO = "SWDIO" }\n\n' +
          '[[decode]]\nid = "sessions"\ndecoder = "swd-sessions"\nversion = 1\ninputs = { transfers = { analysis = "swd" } }\n\n' +
          '[[annotation]]\nid = "member"\nref = "sessions/transfer/377278181"\nlabel = "A transfer of the session"\n',
      );
      run(cli, ["bundle", "fixtures/identify-swd.tickwave", "--sidecar", resolve(sessions, "identify-swd.annotations.toml"), "-o", "fixtures/sessions.bundle.tickwave"]);
      console.log("fixtures/sessions.bundle.tickwave");
      run(cli, ["decode", "fixtures/sessions.bundle.tickwave", "--record", "-o", "fixtures/sessions.record.tickwave"]);
      console.log("fixtures/sessions.record.tickwave");
      for (const name of ["jtag-dap", "cjtag"]) {
        run(cli, ["decode", `../testdata/decoders/${name}.tickwave`, "--recipe", `fixtures/${name}.recipe.toml`, "--record", "-o", `fixtures/${name}.record.tickwave`]);
        console.log(`fixtures/${name}.record.tickwave`);
      }
    } finally {
      for (const path of [vcd, `${vcd}.toml`, sessions]) rmSync(path, { recursive: true, force: true });
    }
  } catch {
    console.log(`${cli} wrote no decode record (see above): the decode tests will skip`);
  }
  for (const [name, text, channels] of [["uart", uartVcd(), ["TX", "RX"]], ["i2c", i2cVcd(), ["SCL", "SDA"]], ["naks", naksVcd(), ["SCL", "SDA", "TX"]], ["spi", spiVcd(4), spiLines(4)], ["octal", spiVcd(8), spiLines(8)]] as const) {
    try {
      const vcd = mkdtempSync(resolve(tmpdir(), `tickwave-${name}-`));
      try {
        writeFileSync(resolve(vcd, `${name}.vcd`), text);
        run(cli, ["convert", "vcd", resolve(vcd, `${name}.vcd`), "-o", `fixtures/${name}.tickwave`, ...channels.flatMap((c) => ["--channel", `top.${c}=${c}`])]);
        console.log(`fixtures/${name}.tickwave`);
      } finally {
        rmSync(vcd, { recursive: true, force: true });
      }
    } catch {
      console.log(`${cli} didn't convert the VCD of ${name} (see above): its tests will skip`);
    }
  }
  try {
    const swd = ["../testdata/decoders/swd-wait-runs.tickwave", "--sidecar", "../crates/render/tests/sidecars/swd-wait-runs.annotations.toml"];
    const renders: [string, string[]][] = [
      ["render-energy", ["fixtures/energy.tickwave", "--width", "480"]],
      ["render-swd", [...swd, "--window", "23000..70000", "--width", "640"]],
      ["render-persistence", ["fixtures/identify-swd.tickwave", "--sidecar", "../crates/render/tests/sidecars/identify-swd-persistence.annotations.toml", "--persistence", "times", "--width", "480"]],
    ];
    for (const [name, args] of renders) {
      run(cli, ["render", ...args, "-o", `fixtures/${name}.svg`]);
      for (const face of ["day", "night"]) run(cli, ["render", ...args, "--face", face, "-o", `fixtures/${name}-${face}.png`]);
      console.log(`fixtures/${name}.svg, ${name}-day.png and ${name}-night.png`);
    }
  } catch {
    console.log(`${cli} drew no render (see above): the render test will skip`);
  }
}

/** SWD at about 4 MHz on 1 ns ticks as a VCD: SELECT, CSW and TAR written, then `reads` pairs
 * of DRW and RDBUFF reads, each bit's SWDIO set at its start and SWCLK high through its second
 * half. */
function swdVcd(reads: number): string {
  const bits: boolean[] = Array(8).fill(false);
  const put = (ap: boolean, read: boolean, addr: number, data: number) => {
    const [a2, a3] = [(addr & 4) !== 0, (addr & 8) !== 0];
    bits.push(true, ap, read, a2, a3, (ap !== read) !== (a2 !== a3), false, true, true, true, false, false);
    if (!read) bits.push(true);
    let ones = 0;
    for (let k = 0; k < 32; k++) {
      const b = ((data >>> k) & 1) === 1;
      ones += Number(b);
      bits.push(b);
    }
    bits.push(ones % 2 === 1);
    if (read) bits.push(true);
    bits.push(false, false);
  };
  put(false, false, 0x8, 0);
  put(true, false, 0x0, 0x2300_0012);
  put(true, false, 0x4, 0x2000_0000);
  for (let k = 0; k < reads; k++) {
    put(true, true, 0xc, 0);
    put(false, true, 0xc, Math.imul(k, 2_654_435_761) >>> 0);
  }
  bits.push(...Array(8).fill(false));
  const out = ["$timescale 1ns $end", "$scope module top $end", "$var wire 1 ! SWCLK $end", '$var wire 1 " SWDIO $end', "$upscope $end", "$enddefinitions $end", "#0", "0!", '0"'];
  // Each half period 115 to 135 ns, as a probe's clock wanders: enough that its blocks don't
  // compress to nothing.
  let [level, at, seed] = [false, 10, 1];
  const half = () => {
    seed = (Math.imul(seed, 1_103_515_245) + 12_345) >>> 0;
    return 115 + (seed >>> 16) % 21;
  };
  for (const b of bits) {
    out.push(`#${at}`, "0!");
    if (b !== level) out.push(`${b ? 1 : 0}"`);
    level = b;
    at += half();
    out.push(`#${at}`, "1!");
    at += half();
  }
  out.push(`#${at}`, "0!");
  return out.join("\n") + "\n";
}

/** A UART's two lines at 115,200 baud, 8 data bits, no parity and 1 stop bit, on 1 ns ticks as a
 * VCD: TX sends two lines of text from 100 us on, and RX answers the first, the stop bit of its "?"
 * low. */
function uartVcd(): string {
  const BIT = 1e9 / 115_200;
  const edges: [number, string][] = [];
  const send = (id: string, from: number, text: string, unstopped: string) => {
    let [at, level] = [from, 1];
    const hold = (to: number, bits: number) => {
      if (to !== level) edges.push([Math.round(at), `${to}${id}`]);
      level = to;
      at += bits * BIT;
    };
    for (const c of text) {
      hold(0, 1);
      for (let k = 0; k < 8; k++) hold((c.charCodeAt(0) >> k) & 1, 1);
      if (c === unstopped) hold(0, 1);
      // An idle after it, so the next start bit is a sure one.
      hold(1, c === unstopped ? 12 : 1);
    }
    return at;
  };
  const end = send("!", 100_000, "hello from TX\r\n\tand a tab\r\n", "");
  send('"', 1_500_000, "ok?go on\r\n", "?");
  edges.sort((a, b) => a[0] - b[0]);
  const out = ["$timescale 1ns $end", "$scope module top $end", "$var wire 1 ! TX $end", '$var wire 1 " RX $end', "$upscope $end", "$enddefinitions $end", "#0", "1!", '1"'];
  for (const [at, change] of edges) out.push(`#${at}`, change);
  out.push(`#${Math.round(end) + 200_000}`, "1!");
  return out.join("\n") + "\n";
}

/** An I2C bus at 400 kHz on 1 ns ticks as a VCD, from 100 us on, SDA changing 300 ns after SCL falls.
 * A memory at 0x50 has a place written and its text read back. A sensor at 0x48 is read the same way
 * and holds the clock for 80 us before it answers. Nobody answers at 0x2C. The memory refuses the
 * last byte written, whose clock has a pulse of 20 ns. */
function i2cVcd(): string {
  const HALF = 1_250;
  const edges: [number, string][] = [];
  let [at, scl, sda] = [100_000, 1, 1];
  const put = (id: "!" | '"', to: number, after = 0) => {
    if (to !== (id === "!" ? scl : sda)) edges.push([at + after, `${to}${id}`]);
    if (id === "!") scl = to;
    else sda = to;
  };
  // From SCL's fall to its rise, with SDA put on the way.
  const rise = (to: number, held = 0) => {
    put('"', to, 300);
    at += HALF + held;
    put("!", 1);
    at += HALF;
  };
  const start = () => {
    if (scl === 0) rise(1);
    put('"', 0);
    at += HALF;
    put("!", 0);
  };
  const byte = (v: number, ack = 0, held = 0) => {
    for (let k = 7; k >= 0; k--) {
      rise((v >> k) & 1, k === 7 ? held : 0);
      put("!", 0);
    }
    rise(ack);
    put("!", 0);
  };
  const stop = () => {
    rise(0);
    put('"', 1);
    at += 20_000;
  };
  const text = [...Buffer.from("hello from 0x50\r\n")];
  start();
  [0xa0, 0x00].forEach((v) => byte(v));
  start();
  byte(0xa1);
  text.forEach((v, k) => byte(v, k === text.length - 1 ? 1 : 0));
  stop();
  start();
  [0x90, 0x00].forEach((v) => byte(v));
  start();
  byte(0x91);
  byte(0x19, 0, 80_000);
  byte(0x80, 1);
  stop();
  start();
  byte(0x58, 1);
  stop();
  start();
  [0xa0, 0x10].forEach((v) => byte(v));
  // In the low before the byte's first bit.
  edges.push([at + 600, "1!"], [at + 620, "0!"]);
  byte(0xee, 1);
  stop();
  edges.sort((a, b) => a[0] - b[0]);
  const out = ["$timescale 1ns $end", "$scope module top $end", "$var wire 1 ! SCL $end", '$var wire 1 " SDA $end', "$upscope $end", "$enddefinitions $end", "#0", "1!", '1"'];
  for (const [when, change] of edges) out.push(`#${when}`, change);
  out.push(`#${at + 80_000}`, "1!");
  return out.join("\n") + "\n";
}

/** An I2C bus at 400 kHz on 1 ns ticks as a VCD, whose controller asks 0x48 a hundred times from
 * 100 us on and gets no answer, and a UART's line at 115,200 baud with even parity that sends
 * "hello" from 2 ms on, the parity of its last byte wrong. */
function naksVcd(): string {
  const [HALF, BIT] = [1_250, 1e9 / 115_200];
  const edges: [number, string][] = [];
  let at = 100_000;
  for (let n = 0; n < 100; n++) {
    edges.push([at, '0"']);
    at += HALF;
    // 0x48 to be written, and the high of a bus nobody answers on.
    for (const bit of [1, 0, 0, 1, 0, 0, 0, 0, 1]) {
      edges.push([at, "0!"], [at + 300, `${bit}"`], [at + HALF, "1!"]);
      at += 2 * HALF;
    }
    edges.push([at, "0!"], [at + 300, '0"'], [at + HALF, "1!"], [at + 2 * HALF, '1"']);
    at += 20_000;
  }
  let tx = 2_000_000;
  for (const c of "hello") {
    const bits = Array.from({ length: 8 }, (_, k) => (c.charCodeAt(0) >> k) & 1);
    const parity = bits.reduce((a, b) => a ^ b, c === "o" ? 1 : 0);
    for (const bit of [0, ...bits, parity, 1]) {
      edges.push([Math.round(tx), `${bit}#`]);
      tx += BIT;
    }
  }
  edges.sort((a, b) => a[0] - b[0]);
  const out = ["$timescale 1ns $end", "$scope module top $end", "$var wire 1 ! SCL $end", '$var wire 1 " SDA $end', "$var wire 1 # TX $end", "$upscope $end", "$enddefinitions $end", "#0", "1!", '1"', "1#"];
  for (const [when, change] of edges) out.push(`#${when}`, change);
  out.push(`#${at + 80_000}`, "1!");
  return out.join("\n") + "\n";
}

/** An SPI bus's channels with `on` data lines. */
function spiLines(on: number): string[] {
  return ["SCK", "CS", ...Array.from({ length: on }, (_, k) => `IO${k}`)];
}

/** A flash on `on` data lines, in mode 0 at 10 MHz on 1 ns ticks as a VCD, from 10 us on. Its ID; text
 * read on one line; the same read on all of them, its address too, by 0xEB on four and 0xCB on eight;
 * and a transaction that ends inside a byte. The controller holds IO3 high while it uses one line, and
 * the device answers 12 ns after the clock falls. */
function spiVcd(on: 4 | 8): string {
  const HALF = 50;
  const LATE = 12;
  const names = spiLines(on);
  const id = (line: number) => String.fromCharCode(33 + line);
  const levels: number[] = names.map((n) => (n === "CS" || n === "IO3" ? 1 : 0));
  const first = names.map((_, k) => `${levels[k]}${id(k)}`);
  const edges: [number, string][] = [];
  let at = 10_000;
  const put = (line: number, to: number, after = 0) => {
    if (levels[line] !== to) edges.push([at + after, `${to}${id(line)}`]);
    levels[line] = to;
  };
  // A clock: its lines put out while it's low, then its rise and its fall.
  const clock = (lines: readonly (readonly [number, number])[], late = 0) => {
    for (const [line, to] of lines) put(2 + line, to, late);
    at += HALF;
    put(0, 1);
    at += HALF;
    put(0, 0);
  };
  const byte = (out: number, back: number | null = null, bits = 8) => {
    for (let k = 7; k > 7 - bits; k--) {
      if (back !== null) put(3, (back >> k) & 1, LATE);
      clock([[0, (out >> k) & 1]]);
    }
  };
  const wide = (v: number, late = 0) => {
    for (let shift = 8 - on; shift >= 0; shift -= on) clock(Array.from({ length: on }, (_, k) => [k, (v >> (shift + k)) & 1] as const), late);
  };
  const select = () => put(1, 0);
  const release = () => {
    at += HALF;
    put(1, 1);
    at += HALF;
    // Back to one line, as the controller holds the others.
    names.forEach((n, line) => line > 1 && put(line, n === "IO3" ? 1 : 0));
    at += 400;
  };
  const text = [...Buffer.from("hello from flash\r\n")];
  select();
  byte(0x9f);
  for (const v of [0xef, 0x40, 0x18]) byte(0, v);
  release();
  select();
  for (const v of [0x03, 0x00, 0x01, 0x00]) byte(v);
  for (const v of text) byte(0, v);
  release();
  select();
  byte(on === 4 ? 0xeb : 0xcb);
  for (const v of [0x00, 0x01, 0x00, 0xf0]) wide(v);
  for (const v of text) wide(v, LATE);
  release();
  select();
  byte(0x9f);
  byte(0, 0xef, 3);
  release();
  edges.sort((a, b) => a[0] - b[0]);
  const vars = names.map((n, k) => `$var wire 1 ${id(k)} ${n} $end`);
  const out = ["$timescale 1ns $end", "$scope module top $end", ...vars, "$upscope $end", "$enddefinitions $end", "#0", ...first];
  for (const [when, change] of edges) out.push(`#${when}`, change);
  out.push(`#${at + 5_000}`, first[1]);
  return out.join("\n") + "\n";
}
