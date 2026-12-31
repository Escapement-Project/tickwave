// The page's texts in a language: said by their English, by the form a count takes, and in English
// where the language has none.

import { afterEach, test } from "node:test";
import assert from "node:assert/strict";
import { countForms, eitherSide, inEnglish, of, spoken, tr, trIn, trMark, trN, trParts, type Language } from "../src/tr.ts";

const RUSSIAN: Language = {
  language: "ru",
  texts: {
    "Close the window": "Закрыть окно",
    "a level|Low": "Низкий",
    "{file}: {why}": "{why} ({file})",
    "the first {n} of {all}": "из {all} первые {n}",
    "{n} edges": { one: "{n} фронт", few: "{n} фронта", many: "{n} фронтов" },
    "{n} rows": { one: "{n} строка", other: "{n} строк" },
    "{n} hidden": { one: "скрыта {n}", few: "скрыто {n}", many: "скрыто {n}" },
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
  assert.deepEqual([countForms("{n} edge", "{n} edges"), countForms("note", "notes")], [["{n} фронт", "{n} фронта", "{n} фронтов"], ["note", "notes"]], "all that a count's word may be, for its room");
  assert.deepEqual(trParts("{file}: {why}"), [{ name: "why" }, { text: " (" }, { name: "file" }, { text: ")" }]);
  assert.deepEqual(eitherSide(trParts("the first {n} of {all}"), "n", { all: "12" }), ["из 12 первые ", ""]);
  const hidden = (n: number) => trN(n, "{n} hidden", { n });
  assert.deepEqual([1, 2].map(hidden), ["скрыта 1", "скрыто 2"], "the same in English for any count");
  speaks({ language: "ru", texts: { "Close the window": "", "{n} edges": { one: "", few: "{n} фронта" }, "the first {n} of {all}": "первые {n}" } });
  assert.deepEqual([of(LATER), edges(1), edges(2)], [LATER, "1 edge", "2 фронта"], "a blank is still to be filled in");
  assert.deepEqual(trParts("the first {n} of {all}").length, 4, "in English, as the page looks for each part");
  speaks(RUSSIAN);
  assert.deepEqual(inEnglish(() => [of(LATER), edges(2)]), [LATER, "2 edges"]);
  assert.throws(() => inEnglish(() => { throw new Error(); }));
  assert.equal(of(LATER), "Закрыть окно", "the screen again, whatever came of the file");
  assert.equal(trN(3, "{n} row", "{n} rows", { n: 3 }), "3 строк", "a form that is missing");
  assert.equal(tr("constructor"), "constructor", "no text of the language's, though every object has it");
});
