// A whole file in memory read as a page reads one: opened from its end, and each call asked again
// with the bytes it lacked handed in. For check.mjs and refusals.mjs.
import { readFileSync } from "node:fs";
import { initSync, footerStart, Recording } from "./pkg/escapement_tickwave_wasm.js";

initSync({ module: readFileSync(new URL("./pkg/escapement_tickwave_wasm_bg.wasm", import.meta.url)) });

/// The recording `file` holds, from its footer.
export function open(file) {
  const from = footerStart(file.subarray(Math.max(0, file.length - 32768)), file.length);
  return new Recording(file.subarray(from), file.length);
}

/// What `read` answers of `rec`, `file`'s recording, each range it lacks handed in through `edit`.
export function ask(rec, file, read, edit = (bytes) => bytes) {
  const mine = new Map();
  for (;;) {
    for (const [from, to] of mine) rec.hand(from, edit(file.subarray(from, to)));
    const got = read();
    if (got !== undefined) return got;
    const lacks = rec.missing();
    if (lacks.length === 0 || mine.has(lacks[0])) throw new Error("a read stopped short of its bytes");
    for (let i = 0; i < lacks.length; i += 2) mine.set(lacks[i], lacks[i + 1]);
  }
}
