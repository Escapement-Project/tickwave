// What a recording's decoders find, kept in the copy that the Open page saves: the browser's
// converter, run in Node, has to write the bytes that `tickwave decode --record` writes, and to
// decode the recording again only where its decoders ask for it.

import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { bundleFile } from "../scripts/node-convert.ts";
import { openTickwave } from "../scripts/node-wasm.ts";

const at = (name: string) => new URL(`../fixtures/${name}`, import.meta.url).pathname;
/** One with a `[[decode]]` table, and the same after `tickwave decode --record`. */
const [PLAIN, RECORDED] = [at("decoding.bundle.tickwave"), at("decoding.record.tickwave")];
const skip = !existsSync(RECORDED) && "needs target/release/tickwave: scripts/generate.ts writes them with it";
const same = (a: Uint8Array, path: string) => assert.ok(Buffer.from(a).equals(readFileSync(path)), `the bytes of ${path}`);

/** The hand-written file in the recording at `path`. What it includes is the recording's own. */
async function sidecarIn(path: string): Promise<Record<string, string>> {
  const files = await (await openTickwave(path)).bundle();
  return Object.fromEntries(Object.entries(files!).filter(([name]) => name.endsWith(".toml")));
}

/** What `bundleFile` gives, and how many times it decoded. */
function kept(path: string, files: Record<string, string>, decoded?: boolean, had?: Uint8Array) {
  let passes = 0;
  const made = bundleFile(path, files, decoded, had, { start: (pass) => void (passes += pass === "decode" ? 1 : 0) });
  return { ...made, passes };
}

test("a copy asked to hold what was decoded is the command's, and one asked to hold none has none", { skip }, async () => {
  const files = await sidecarIn(PLAIN);
  const made = kept(PLAIN, files, true);
  same(made.file, RECORDED);
  assert.equal(made.passes, 1);
  assert.ok(made.record!.length > 0);

  const without = kept(RECORDED, files);
  same(without.file, PLAIN);
  assert.deepEqual([without.passes, without.record], [0, undefined]);
});

test("a record that still holds is kept, whether the recording has it or an earlier copy had, and any other is written again", { skip }, async () => {
  const files = await sidecarIn(PLAIN);
  const own = kept(RECORDED, files, true);
  same(own.file, RECORDED);
  assert.equal(own.passes, 0);
  const again = kept(PLAIN, files, true, own.record);
  same(again.file, RECORDED);
  assert.equal(again.passes, 0);

  // Of another decoder, neither is taken.
  const other = Object.fromEntries(Object.entries(files).map(([name, text]) => [name, text.replaceAll('id = "wire"', 'id = "link"').replaceAll('analysis = "wire"', 'analysis = "link"')]));
  assert.notDeepEqual(other, files);
  const changed = kept(RECORDED, other, true, own.record);
  assert.equal(changed.passes, 1);
  assert.notDeepEqual(changed.record, own.record);
  // What an earlier copy had counts where the recording's own doesn't.
  assert.equal(kept(RECORDED, other, true, changed.record).passes, 0);

  for (const broken of [new Uint8Array(), own.record!.slice(0, 40), own.record!.slice(0, -1), own.record!.map((b, i) => (i === 60 ? b ^ 1 : b))]) {
    const mended = kept(PLAIN, files, true, broken);
    assert.equal(mended.passes, 1);
    same(mended.file, RECORDED);
  }
});

test("without a decoder there is nothing to keep", { skip }, async () => {
  const [[name, text]] = Object.entries(await sidecarIn(PLAIN));
  const none = { [name]: text.slice(0, text.indexOf("[[")) };
  const made = kept(PLAIN, none, true);
  assert.deepEqual([made.passes, made.record], [0, undefined]);
});
