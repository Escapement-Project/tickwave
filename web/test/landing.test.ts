// Where the notes on a recording lie in a merge of it, against where `tickwave merge` puts the same
// ones: its decoder's, which come along with a recording, are taken here as if made by hand.

import { after, test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { openTickwave } from "../scripts/node-wasm.ts";
import { channelStart, type Mapping, type RecordingInfo } from "../src/source.ts";
import type { Analysis } from "../src/annotations.ts";
import type { Note } from "../../site/carry.ts";
import { landed } from "../../site/landing.ts";
import { tickwaveCommand } from "./cli.ts";

const REPO = new URL("../..", import.meta.url).pathname;
const OUT = mkdtempSync(join(tmpdir(), "tickwave-landing-"));
after(() => rmSync(OUT, { recursive: true, force: true }));
const merge = (name: string, ...args: string[]) => {
  const out = join(OUT, `${name}.tickwave`);
  execFileSync(...tickwaveCommand("merge", ...args, "-o", out), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
  return out;
};
const same = (info: RecordingInfo) => new Map(info.channels.map((c) => [c.name, c.name]));
const note = (a: { id: string; start: number; end: number | null; channels: readonly string[] | null }): Note => ({ fields: { id: a.id }, start: a.start, end: a.end, channels: a.channels });

const fixture = (name: string) => join(REPO, "web/fixtures", name);
const OWN = fixture("identify-swd.bundle.tickwave");
/** identify-swd at a clock of its own, from a merge that stretched it by 700 ppm. */
const stretched = merge("stretched", OWN, fixture("energy.tickwave"), "--stretch", "1=+700ppm", "--channel", "2:DIO0");

for (const [name, own, ...args] of [
  ["one stretched", OWN, "--stretch", "1=+1000ppm", "--align", "1=1.5ms"],
  ["one whose ticks are closer together there", OWN, "--stretch", "1=-1000ppm", "--offset", "SWDIO=3us"],
  ["one that is a merge itself, stretched again", stretched, "--stretch", "1=-1200ppm", "--align", "1=2ms"],
] as const) {
  test(`notes lie where tickwave merge puts a decoder's: ${name}`, async () => {
    const [was, now] = [await openTickwave(own), await openTickwave(merge("merged", own, fixture("swd50-cut.tickwave"), ...args))];
    const [notes, there] = [(await was.annotations(null))!.list.filter((a) => a.source !== null), new Map((await now.annotations(null))!.list.map((a) => [a.id, a]))];
    const got = landed({ notes: notes.map(note), laid: [] }, was.info, now.info, same(was.info)).notes;
    assert.ok(got.length > 500, `${got.length} notes`);
    const place = (n: Pick<Note, "start" | "end">) => ({ start: n.start, end: n.end });
    assert.deepEqual(got.map(place), notes.map((a) => place(there.get(a.id)!)));
    // It isn't where they were.
    assert.notDeepEqual(got.map(place), notes.map(place));
  });
}

test("notes on channels of several sources, or moved apart, lie where tickwave merge puts a program's", async () => {
  const two = merge("two", fixture("identify-swd.tickwave"), fixture("energy.tickwave"), "--stretch", "1=+300ppm");
  const own = await openTickwave(two);
  const names = own.info.channels.map((c) => c.name);
  const edges = own.info.channels.flatMap((c) => (c.kind === "digital" ? [c.name] : []));
  let seed = 7;
  const next = (n: number) => Math.floor(((seed = (seed * 48271) % (2 ** 31 - 1)) / 2 ** 31) * n);
  const notes = Array.from({ length: 400 }, (_, i) => {
    const start = next(own.info.length - 1000);
    const on = names.filter(() => next(3) === 0);
    const measure = { channel: edges[next(edges.length)], what: "duration" };
    return { id: `n${i}`, start, ...(on.length > 0 && { channels: on }), ...(next(3) > 0 && { end: start + 1 + next(1000), ...(next(4) === 0 && { measure }) }) };
  });
  const recording_id = own.info.contentId;
  writeFileSync(join(OUT, "p.jsonl"), [{ format: "tickwave-annotations/1", source: "p", recording_id }, ...notes].map((l) => `${JSON.stringify(l)}\n`).join(""));
  writeFileSync(join(OUT, "two.annotations.toml"), `format = "tickwave-annotations/1"\nrecording_id = "${recording_id}"\ninclude = ["p.jsonl"]\n`);
  execFileSync(...tickwaveCommand("bundle", two, "-o", join(OUT, "noted.tickwave")), { cwd: REPO, stdio: ["ignore", "ignore", "pipe"] });
  const now = await openTickwave(merge("further", join(OUT, "noted.tickwave"), fixture("middle-gap.tickwave"), "--stretch", "1=-900ppm", "--align", "1=1ms", "--offset", "SWDIO=3us", "--offset", "V=5us", "--offset", "I=5us"));
  const there = new Map((await now.annotations(null))!.list.map((a) => [a.id, a]));
  const got = landed({ notes: notes.map((n): Note => ({ fields: n, start: n.start, end: n.end ?? null, channels: n.channels ?? null })), laid: [] }, own.info, now.info, same(own.info)).notes;
  const wrong = got.flatMap((n) => {
    const { start, end } = there.get(`p/${n.fields.id}`)!;
    return n.start === start && n.end === end ? [] : [{ ...n, core: [start, end] }];
  });
  assert.deepEqual(wrong, []);
});

test("a note between two of a slow clock's ticks stays between them, and past the earlier", async () => {
  // A merge with identify-swd ticks at 12 GHz, 125 for each of energy's.
  const own = await openTickwave(merge("twelve", fixture("energy.tickwave"), fixture("identify-swd.tickwave")));
  const now = await openTickwave(merge("aligned", join(OUT, "twelve.tickwave"), fixture("middle-gap.tickwave"), "--align", "1=1ms"));
  const at = (t: number) => landed({ notes: [note({ id: "a", start: t, end: null, channels: ["DIO0"] })], laid: [] }, own.info, now.info, same(own.info)).notes[0].start;
  const [tick, next] = [at(1250), at(1375)];
  assert.equal(next - tick, 125);
  assert.deepEqual([at(1251), at(1310), at(1374)], [tick + 1, tick + 60, tick + 124]);
});

/** A recording of the channel D, `num` ticks a second, each tick of its source `m` of them, the channel moved by `offset` of those. */
const made = (num: number, m: Mapping["m"], offset = 0) =>
  ({ timebase: { num, den: 1 }, length: 1e6, channels: [{ kind: "digital", name: "D", start: 0, end: 1e6, map: { origin: 0, offset, m } }] }) as unknown as RecordingInfo;
const span = (own: RecordingInfo, there: RecordingInfo, start: number, end: number) => {
  const [n] = landed({ notes: [note({ id: "a", start, end, channels: ["D"] })], laid: [] }, own, there, same(own)).notes;
  return [n.start, n.end];
};

test("where the merge's ticks are the coarser, a span has at least one, and a time between two of its source's isn't on the earlier", () => {
  const [ten, one] = [{ num: 10, den: 1 }, { num: 1, den: 1 }];
  // Two of the source's ticks lie on one of the merge's.
  assert.deepEqual(span(made(1000, one), made(500, { num: 1, den: 2 }), 10, 11), [5, 6]);
  // A tick past the source's 10th is a fifth of one there.
  assert.deepEqual(span(made(1000, ten), made(200, { num: 2, den: 1 }), 101, 200), [21, 40]);
});

test("a channel moved on the recording already moves by what the merge adds to that", () => {
  const one = { num: 1, den: 1 };
  assert.deepEqual(span(made(1000, one, 30), made(1000, one, 30), 100, 200), [100, 200]);
  assert.deepEqual(span(made(1000, one, 30), made(1000, one, 45), 100, 200), [115, 215]);
});

test("a decoded item is there where its wire's part is, by the tick its citation has", async () => {
  const own = await openTickwave(fixture("identify-swd.tickwave"));
  const cut = await openTickwave(merge("cut", fixture("identify-swd.tickwave"), fixture("middle-gap.tickwave"), "--align", "1=1ms", "--keep", "SWDIO=378ms..380ms", "--keep", "SWCLK=378ms..380ms"));
  const clk = cut.info.channels.find((c) => c.name === "SWCLK")!;
  assert.ok(channelStart(clk) > 300_000_000, "the wire is cut there");
  const swd = { id: "swd", decoder: "swd", version: 1, inputs: { SWCLK: "SWCLK", SWDIO: "SWDIO" }, settings: {} } as unknown as Analysis;
  const over = { ...swd, id: "over", inputs: { port: { analysis: "swd" } } } as unknown as Analysis;
  const { holds } = landed({ notes: [], laid: [] }, own.info, cut.info, same(own.info));
  const at = (ref: string, decode = [swd, over]) => holds!(ref, decode);
  assert.deepEqual([at("swd/read/379000000"), at("swd/read/379000000.2"), at("over/word/379000000")], [true, true, true]);
  assert.deepEqual([at("swd/read/377094557"), at("over/word/377094557"), at("other/read/379000000"), at("swd/read/379000000", [])], [false, false, false, false]);
});
