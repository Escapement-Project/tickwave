// Prints the names of the sidecar files a .tickwave file bundles as JSON, read through the WASM
// decoder in Node: an empty list for one that bundles none. With a name, that file's text. The
// browser tests read a saved recording's bundle in a process of their own.
//
//   node scripts/bundled.ts FILE.tickwave [NAME]

import { openTickwave } from "./node-wasm.ts";

const files = await (await openTickwave(process.argv[2])).bundle();
const name = process.argv[3];
if (name === undefined) console.log(JSON.stringify(Object.keys(files ?? {}).sort()));
else process.stdout.write(files![name]);
