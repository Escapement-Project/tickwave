// The browser's converter, run in Node through the same WASM module and requests: for every case in
// testdata/import/converted.json it must write the CLI's bytes exactly, with the same settings, and
// the facts the case pins; for every capture fixture in described.json it must offer the channels
// the case lists. Its merge is held to merged.json the same way, and its export to what the CLI
// writes and says of the same recording. The CLI runs through cargo
// (crates/convert-wasm/build.sh builds the module first). import's tests read the tables too.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import { failed } from "../../site/capture.ts";
import { convertFiles, describeFiles, exportFile, mergeFiles, repairFile, trimFile } from "../scripts/node-convert.ts";
import { openTickwave } from "../scripts/node-wasm.ts";
import { DEFAULTS, type ExportAsk, type MergeSettings, type Settings, type SourceKind } from "../src/convert/protocol.ts";
import { tickwaveCommand } from "./cli.ts";
import { v0Copy } from "./saleae-v0.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const DATA = join(REPO, "testdata");
const OUT = mkdtempSync(join(tmpdir(), "tickwave-convert-"));
after(() => rmSync(OUT, { recursive: true, force: true }));

/** Runs the CLI and gives what it printed. */
function cli(args: string[]): string {
  return execFileSync(...tickwaveCommand(...args), { cwd: REPO, stdio: ["ignore", "pipe", "pipe"] }).toString();
}

const IDENTIFY_V0 = v0Copy(join(DATA, "saleae/identify-swd"), join(OUT, "identify-swd-v0"));
const SWD50_V0 = v0Copy(join(DATA, "saleae/swd50-cut"), join(OUT, "swd50-cut-v0"));

/** A capture fixture as a table names it. */
interface Source {
  name: string;
  kind: SourceKind;
  /** A Saleae export's directory, or the one file, under testdata/. */
  source: string;
  /** A version 0 copy of the export, written first. */
  v0?: boolean;
  /** Files put beside the export's: a copy of one of its files, or text. */
  add?: [string, { copy: string } | { text: string }][];
}

interface Described extends Source {
  expect: { channels: [string, boolean, number | null, string | null][]; skipped: [string, string][]; notes?: string[]; rateMissing: boolean };
}

interface Converted extends Source {
  settings: Partial<Settings>;
  args: string[];
  expect: { contentId: string; files: string[]; title: string | null; meta: Record<string, string>; converter: string; rate: string | null; codes: [string, number | null][] };
}

const table = <T>(name: string): T[] => (JSON.parse(readFileSync(join(DATA, "import", name), "utf8")) as { cases: T[] }).cases;

/** Where a case's capture is on disk: the fixture, or a copy made as the case says. */
function capture(c: Source): string {
  const from = join(DATA, c.source);
  if (!c.v0 && !c.add) return from;
  const dir = mkdtempSync(join(OUT, "capture-"));
  if (c.v0) v0Copy(from, dir);
  else for (const f of readdirSync(from)) copyFileSync(join(from, f), join(dir, f));
  for (const [name, how] of c.add ?? []) {
    if ("copy" in how) copyFileSync(join(dir, how.copy), join(dir, name));
    else writeFileSync(join(dir, name), how.text);
  }
  return dir;
}

/** The files the page hands the worker: a Saleae export's, or the one file. */
const files = (kind: SourceKind, source: string) => (kind === "saleae" ? readdirSync(source).map((f) => join(source, f)) : [source]);

for (const c of table<Converted>("converted.json")) {
  test(`the browser's converter writes the CLI's bytes: ${c.name}`, () => {
    const source = capture(c);
    const native = join(OUT, `${c.name}.cli.tickwave`);
    cli(["convert", c.kind, source, "-o", native, ...c.args]);
    const { file, codes } = convertFiles(c.kind, files(c.kind, source), c.settings);
    writeFileSync(join(OUT, `${c.name}.wasm.tickwave`), file);
    assert.ok(Buffer.from(file).equals(readFileSync(native)), `${c.name}: the bytes differ (both in ${OUT})`);
    const h = JSON.parse(cli(["info", "--json", native])).header;
    const analog = (h.channels as { name: string; kind: string; coding?: { type: string; bits?: number } }[]).filter((ch) => ch.kind === "analog");
    const facts = {
      contentId: h.content_id,
      files: h.sources[0].files,
      title: h.title ?? null,
      meta: h.meta ?? {},
      converter: /\((.*)\)$/.exec(h.sources[0].converter)?.[1],
      rate: h.sources[0].rate ?? null,
      codes: analog.map((ch) => [ch.name, ch.coding && ["codes", "int"].includes(ch.coding.type) ? ch.coding.bits : null]),
    };
    assert.deepEqual(facts, c.expect, `${c.name}: the header's facts`);
    assert.deepEqual(codes, c.expect.codes, `${c.name}: the codes the converter reports`);
  });
}

interface Merged {
  name: string;
  /** `file` under the repository's root, `sidecar` under web/fixtures. */
  inputs: { file: string; sidecar: string[]; align: string | null; channels: [string, string][] }[];
  settings: Omit<MergeSettings, "stem" | "level" | "blockKib">;
  stem: string;
  args: string[];
  expect: {
    contentId: string;
    title: string | null;
    meta: Record<string, string>;
    sources: { files: string[]; title: string | null; converter: string | null; origin: number; align: number | null }[];
    bundled: string[];
  };
}

for (const c of table<Merged>("merged.json")) {
  test(`the browser's merge writes the CLI's bytes: ${c.name}`, async () => {
    // Each input in a folder of its own, with its sidecar and nothing else beside it, which the
    // CLI reads where the recording bundles none, as the page reads the files given with it.
    const dir = mkdtempSync(join(OUT, "merge-"));
    const fixture = (name: string) => join(REPO, "web/fixtures", name);
    const paths = c.inputs.map((i, j) => {
      mkdirSync(join(dir, `${j}`));
      for (const s of i.sidecar) copyFileSync(fixture(s), join(dir, `${j}`, s));
      const to = join(dir, `${j}`, basename(i.file));
      copyFileSync(join(REPO, i.file), to);
      return to;
    });
    const native = join(dir, `${c.stem}.tickwave`);
    cli(["merge", ...paths, "-o", native, ...c.args]);
    const { file } = mergeFiles(paths, (files) => ({
      inputs: c.inputs.map((i, j) => ({
        file: files[j],
        stem: basename(i.file, ".tickwave"),
        align: i.align,
        channels: i.channels,
        ...(i.sidecar.length > 0 && { annotations: Object.fromEntries(i.sidecar.map((s) => [s, readFileSync(fixture(s), "utf8")])) }),
      })),
      ...c.settings,
      level: DEFAULTS.level,
      blockKib: DEFAULTS.blockKib,
      stem: c.stem,
    }));
    writeFileSync(join(dir, `${c.stem}.wasm.tickwave`), file);
    assert.ok(Buffer.from(file).equals(readFileSync(native)), `${c.name}: the bytes differ (both in ${dir})`);
    const h = JSON.parse(cli(["info", "--json", native])).header;
    const facts = {
      contentId: h.content_id,
      title: h.title ?? null,
      meta: h.meta ?? {},
      sources: (h.sources as { files: string[]; title?: string; converter?: string; origin: number; align?: number }[]).map((s) => ({
        files: s.files,
        title: s.title ?? null,
        converter: s.converter?.split(" ").slice(2).join(" ") ?? null,
        origin: s.origin,
        align: s.align ?? null,
      })),
      bundled: Object.keys((await (await openTickwave(native)).bundle()) ?? {}).sort(),
    };
    assert.deepEqual(facts, c.expect, `${c.name}: the header's facts`);
  });
}

for (const [name, from, to, beside] of [
  // Its sidecar lies beside it, as one opened with it does.
  ["identify-swd", 376_700_000, 377_200_000, ["identify-swd.annotations.toml", "identify-swd.swd.jsonl"]],
  ["swd-long.bundle", 10_000_000, 12_000_000, []],
  ["energy", 100_001, 200_002, []],
] as const) {
  test(`the browser's trim writes the CLI's bytes and counts its annotations: ${name}`, () => {
    const dir = mkdtempSync(join(OUT, "trim-"));
    for (const f of [`${name}.tickwave`, ...beside]) copyFileSync(join(REPO, "web/fixtures", f), join(dir, f));
    const recording = join(dir, `${name}.tickwave`);
    const part = join(dir, "part.tickwave");
    const [program, args] = tickwaveCommand("trim", recording, "--window", `${from}..${to}`, "-o", part);
    const { status, stderr } = spawnSync(program, args, { cwd: REPO, encoding: "utf8" });
    assert.equal(status, 0, stderr);
    const annotations = beside.length > 0 ? Object.fromEntries(beside.map((f) => [f, readFileSync(join(dir, f), "utf8")])) : null;
    const { file, kept, outside } = trimFile(recording, { stem: name, from, to, name: "part.tickwave", annotations });
    assert.ok(Buffer.from(file).equals(readFileSync(part)), `${name}: the bytes differ (both in ${dir})`);
    const counted = /with ([\d,]+) annotations?, ([\d,]+) outside/.exec(stderr)?.slice(1).map((n) => Number(n.replaceAll(",", "")));
    assert.deepEqual([kept, outside], counted ?? [0, 0], stderr);
  });
}

for (const [what, name, to, passes, lost] of [
  ["its samples cut off", "swd50-cut", 60_000, 1, null],
  // A gap's record before the cut can't stay.
  ["one written again", "energy", 3_200, 2, null],
  // Its bundle is whole, and its trailer isn't there.
  ["one with notes in it", "swd-long.bundle", -10, 1, "left out what the bundled hand-written file holds: "],
] as const) {
  test(`the browser's repair writes the CLI's bytes and says what it says: ${what}`, () => {
    const dir = mkdtempSync(join(OUT, "repair-"));
    const cut = join(dir, "cut.tickwave");
    const bytes = readFileSync(join(REPO, "web/fixtures", `${name}.tickwave`)).subarray(0, to);
    writeFileSync(cut, bytes);
    const copy = join(dir, "copy.tickwave");
    const [program, args] = tickwaveCommand("repair", cut, "-o", copy);
    const { status, stderr } = spawnSync(program, args, { cwd: REPO, encoding: "utf8" });
    assert.equal(status, 0, stderr);
    const read: number[] = [];
    const { file, said } = repairFile(cut, "copy", {
      start: (pass, channel, total) => (assert.deepEqual([pass, channel, total], ["read", "cut.tickwave", bytes.length]), read.push(0)),
      step: (n) => (read[read.length - 1] += n),
    });
    assert.ok(Buffer.from(file).equals(readFileSync(copy)), `the bytes differ (both in ${dir})`);
    assert.deepEqual(read, Array(passes).fill(bytes.length));
    for (const line of said) assert.ok(stderr.includes(line), `${line}\nisn't in\n${stderr}`);
    assert.equal(said.some((line) => lost !== null && line.startsWith(lost)), lost !== null, said.join("\n"));
  });
}

for (const [what, bytes, why] of [
  ["before anything whole", () => readFileSync(join(REPO, "web/fixtures/identify-swd.tickwave")).subarray(0, 100), "the file holds no whole declaration"],
  ["of a trimmed one", trimmedAndCut, "it states the spans its channels keep, as a moved, trimmed or merged recording does, so it isn't repaired: make it again from its sources"],
] as const) {
  test(`the browser's repair says why it can't finish one cut off: ${what}`, () => {
    const cut = join(mkdtempSync(join(OUT, "unrepairable-")), "cut.tickwave");
    writeFileSync(cut, bytes());
    assert.throws(() => repairFile(cut, "copy", { start: () => {}, step: () => {} }), (e: Error) => (assert.equal(e.message, why), true));
  });
}

function trimmedAndCut(): Uint8Array {
  const { file } = trimFile(join(REPO, "web/fixtures/identify-swd.tickwave"), { stem: "part", from: 376_700_000, to: 377_200_000, name: "part.tickwave", annotations: null });
  return file.subarray(0, -15);
}

for (const c of table<Described>("described.json")) {
  test(`the browser's converter offers what described.json says: ${c.name}`, () => {
    const d = describeFiles(c.kind, files(c.kind, capture(c)));
    const offered = {
      channels: d.channels.map((ch) => [ch.name, ch.analog, ch.count, ch.unit]),
      skipped: d.skipped.map((s) => [s.name, s.reason]),
      notes: d.notes,
      rateMissing: d.rateMissing,
    };
    assert.deepEqual(offered, { notes: [], ...c.expect });
  });
}

for (const [name, ask] of Object.entries<ExportAsk>({
  "a VCD": { format: "vcd", channels: ["DIO0", "V", "P", "range"], window: null, rate: null },
  "a window as a VCD": { format: "vcd", channels: ["I", "DIO0"], window: [100_001, 200_002], rate: null },
  "a session file": { format: "sr", channels: ["I", "P", "DIO0", "V"], window: null, rate: null },
  "a window as a session file at a rate": { format: "sr", channels: ["DIO0", "I"], window: [100_001, 200_002], rate: "12.5k" },
})) {
  test(`the browser's export writes the CLI's bytes and says what they lack in its words: ${name}`, () => {
    const from = join(REPO, "web/fixtures/energy.tickwave");
    const to = join(OUT, `${name}.${ask.format}`);
    const { channels, window, rate } = ask;
    const args = [...channels.flatMap((c) => ["--channel", c]), ...(window ? ["--window", window.join("..")] : []), ...(rate === null ? [] : ["--rate", rate])];
    const [program, given] = tickwaveCommand("export", from, "-o", to, ...args);
    const { status, stderr } = spawnSync(program, given, { cwd: REPO, encoding: "utf8" });
    assert.equal(status, 0, stderr);
    const { file, answer } = exportFile(from, ask);
    assert.ok(Buffer.from(file).equals(readFileSync(to)), "the bytes differ");
    // After them, the command says what it wrote.
    const said = stderr.trimEnd().split("\n").slice(0, -1);
    assert.deepEqual(answer, { missing: said.map((line) => line.replace(/^Warning: /, "").replace(/^[a-z]/, (c) => c.toUpperCase())) });
  });
}

test("a session file too large at the exact rate names one that would do, and writes nothing", () => {
  const burst = join(REPO, "web/fixtures/burst.tickwave");
  const ask: ExportAsk = { format: "sr", channels: ["D", "Q"], window: null, rate: null };
  const { file, answer } = exportFile(burst, ask);
  const why = "it takes 1 GHz to have a sample at every edge, and that is 3600.0 GB of samples. Give a lower sample rate, such as 1M";
  assert.deepEqual([file.length, answer], [0, { why, rate: "1M" }]);
  assert.throws(() => exportFile(burst, { ...ask, rate: "50x" }), /^Error: expected a rate in hertz, such as 50000000, 50M or 12\.5M; got "50x"$/);
});

test("a Saleae export's passes: its edges checked once, then codes and encoding, and nothing checks what it wrote", () => {
  const dir = join(DATA, "saleae/swd50-cut");
  const passes: string[] = [];
  convertFiles(
    "saleae",
    readdirSync(dir).map((f) => join(dir, f)),
    { channels: [["digital_4_0", "SWCLK"], ["analog_0", "VTREF"]] },
    { start: (pass, channel, total) => passes.push(`${pass}${channel ? ` ${channel}` : ""} ${total}`) },
  );
  assert.deepEqual(passes, ["check 0", "codes VTREF 50000", "encode 50000"]);
  const identify = join(DATA, "saleae/identify-swd");
  const steps: number[] = [];
  convertFiles("saleae", readdirSync(identify).map((f) => join(identify, f)), { channels: [["digital_3_0", "SWCLK"], ["digital_3_1", "SWDIO"]] }, {
    start: (pass, _, total) => passes.push(`${pass} ${total}`),
    step: (n) => steps.push(n),
  });
  assert.deepEqual(passes.slice(3), ["check 17160", "encode 17160"]);
  assert.deepEqual(steps, [], "fewer than 65,536 items a pass report no step");
});

test("a source's problem comes back as its message, and a channel not there names those that are", () => {
  const dir = join(DATA, "saleae/identify-swd");
  const paths = readdirSync(dir).map((f) => join(dir, f));
  assert.throws(() => convertFiles("saleae", paths, { channels: [["digital_9_0", "X"]] }), /no digital_9_0\.bin in the export/);
  assert.throws(() => convertFiles("vcd", [join(DATA, "import/marker.vcd")], { channels: [["nope", "X"]] }), /no channel "nope"; the source has/);
});

test("a version 0 export with no edges asks for its rate, and a rate that isn't one is refused", () => {
  const paths = readdirSync(SWD50_V0).map((f) => join(SWD50_V0, f));
  assert.throws(() => convertFiles("saleae", paths, { channels: [["digital_4_0", "NRST"]] }), /no edges to infer it from: give the rate the capture ran at$/);
  // The page says it in the viewer's words (crates/viewer/src/tests/saving.rs), which read the rate natively.
  assert.throws(
    () => convertFiles("saleae", paths, { channels: [["digital_4_0", "NRST"]], rate: "50x" }),
    (e: Error) => failed(e.message, false) === 'The conversion failed: expected a rate in hertz, such as 50000000, 50M or 12.5M; got "50x"' || assert.fail(failed(e.message, false)),
  );
  const { file } = convertFiles("saleae", paths, { channels: [["digital_4_0", "NRST"]], rate: "1G" });
  assert.ok(file.length > 0);
});

test("the CLI verifies a version 0 recording at the rate it was made at, not one inferred again", () => {
  // 2 GHz fits every edge of an export inference puts at 1 GHz, so only the recording knows it.
  const out = join(OUT, "identify-swd-v0.2g.tickwave");
  cli(["convert", "saleae", IDENTIFY_V0, "--channel", "digital_3_0=SWCLK", "--rate", "2G", "-o", out]);
  cli(["verify", out, "--against", IDENTIFY_V0]);
});
