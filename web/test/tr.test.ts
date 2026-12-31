// The page's texts in a language: said by their English, by the form a count takes, and in English
// where the language has none.

import { afterEach, test } from "node:test";
import assert from "node:assert/strict";
import { of, spoken, tr, trIn, trMark, trN, type Language } from "../src/tr.ts";

const RUSSIAN: Language = {
  language: "ru",
  texts: {
    "Close the window": "Закрыть окно",
    "a level|Low": "Низкий",
    "{file}: {why}": "{why} ({file})",
    "{n} edges": { one: "{n} фронт", few: "{n} фронта", many: "{n} фронтов" },
    "{n} rows": { one: "{n} строка", other: "{n} строк" },
  },
};
const speaks = (language: Language | null) => Object.assign(globalThis, { [Symbol.for("tickwave.language")]: language });
afterEach(() => speaks(null));

const LATER = trMark("Close the window");
const edges = (n: number) => trN(n, "{n} edge", "{n} edges", { n });

test("a text is said in the language, or in English where that has none", () => {
  const read = () => tr("{file}: {why}", { file: "a.tickwave", why: "no such file" });
  const low = () => [tr("Low"), trIn("a level", "Low")];
  assert.deepEqual([spoken(), of(LATER), read(), ...low()], [null, LATER, "a.tickwave: no such file", "Low", "Low"]);
  assert.deepEqual([0, 1, 2, 21].map(edges), ["0 edges", "1 edge", "2 edges", "21 edges"]);
  speaks(RUSSIAN);
  assert.deepEqual([of(LATER), read(), ...low()], ["Закрыть окно", "no such file (a.tickwave)", "Low", "Низкий"]);
  assert.deepEqual([0, 1, 2, 21].map(edges), ["0 фронтов", "1 фронт", "2 фронта", "21 фронт"]);
  assert.equal(trN(3, "{n} row", "{n} rows", { n: 3 }), "3 строк", "a form that is missing");
  assert.equal(tr("constructor"), "constructor", "no text of the language's, though every object has it");
});
