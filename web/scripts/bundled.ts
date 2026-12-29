// Prints the names of the sidecar files a .tickwave file bundles as JSON, read through the WASM
// decoder in Node: an empty list for one that bundles none. With a name, that file's text, which for
// a generator's file is its first line. With --notes, every annotation as `<id>: <label>`, as JSON.
// The browser tests read a saved recording's bundle in a process of their own.
//
//   node scripts/bundled.ts FILE.tickwave [NAME | --notes]

import { openTickwave } from "./node-wasm.ts";

const recording = await openTickwave(process.argv[2]);
const files = await recording.bundle();
const name = process.argv[3];
if (name === "--notes") console.log(JSON.stringify(((await recording.annotations(null))?.list ?? []).map((a) => `${a.id}: ${a.label}`)));
else if (name === undefined) console.log(JSON.stringify(Object.keys(files ?? {}).sort()));
else process.stdout.write(files![name]);
