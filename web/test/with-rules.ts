// Loaded before each test file (package.json's "test"): the page's instance of the rules.
import { readFileSync } from "node:fs";
import { useRules } from "../src/rules.ts";

useRules(new WebAssembly.Module(readFileSync(new URL("../../crates/wasm/pkg/escapement_tickwave_wasm_bg.wasm", import.meta.url))));
