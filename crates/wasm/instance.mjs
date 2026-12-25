// Writes pkg/instance.js from the glue wasm-bindgen made: the same code as a function's body, so
// each call gives the module's exports over an instance and a memory of their own. The glue keeps its
// instance in variables of its own module, which a page has one of. build.sh runs it.
import { readFileSync, writeFileSync } from "node:fs";

const pkg = new URL("./pkg/", import.meta.url);
const glue = readFileSync(new URL("escapement_tickwave_wasm.js", pkg), "utf8");
const last = /^export \{ initSync, __wbg_init as default \};\s*$/m;
const names = [...glue.matchAll(/^export (?:class|function) (\w+)/gm)].map((m) => m[1]);
const body = glue.replace(last, "").replace(/^export (?=class|function)/gm, "");
// Another wasm-bindgen may write its glue another way.
if (!last.test(glue) || names.length === 0 || /^(?:import|export)\b/m.test(body)) {
  console.error("crates/wasm/instance.mjs: this wasm-bindgen's glue isn't laid out as it expects");
  process.exit(1);
}
writeFileSync(new URL("instance.js", pkg), `export function instance() {\n${body}\nreturn { initSync, ${names.join(", ")} };\n}\n`);
writeFileSync(
  new URL("instance.d.ts", pkg),
  `import * as glue from "./escapement_tickwave_wasm.js";\n/** The module's exports over an instance of their own, once \`initSync\` has made it. */\nexport function instance(): Pick<typeof glue, "initSync" | ${names.map((n) => `"${n}"`).join(" | ")}>;\n`,
);
// Node, which the tests run in, takes a .js file for a module only where a package.json says so.
writeFileSync(new URL("package.json", pkg), '{ "type": "module" }\n');
