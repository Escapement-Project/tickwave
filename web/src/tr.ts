// The page's texts, in the reader's language. A text stands in the code in English, in `tr`, and that
// English is what a language's file has its words under (crates/words reads the same files for the app).
// One that the language lacks shows in English, and so does everything on a page that has none.

/** The forms a text that counts takes, by CLDR's names of them. */
type Forms = Readonly<Partial<Record<Intl.LDMLPluralRule, string>>>;

/** A language's file. */
export interface Language {
  /** Its tag, such as "ru". */
  readonly language: string;
  /** Its words for each text, by the text's English. */
  readonly texts: Readonly<Record<string, string | Forms>>;
}

/** Where the page keeps it: tickwave's modules on one page each have a copy of this file. */
const KEPT = Symbol.for("tickwave.language");
const kept = globalThis as { [KEPT]?: Language };

/** The language the page says its texts in; null for English. */
export const spoken = (): Language | null => kept[KEPT] ?? null;

/** What `f` gives, with all that it says in English: for what goes into a file, which others read. `f`
 * says it before it returns: what it starts and lets go on is said as ever. */
export function inEnglish<T>(f: () => T extends PromiseLike<unknown> ? never : T): T {
  const was = kept[KEPT];
  delete kept[KEPT];
  try {
    return f();
  } finally {
    if (was) kept[KEPT] = was;
  }
}

/** What a page posts to each worker it starts, before anything else. */
export interface Speak {
  readonly op: "speak";
  readonly language: Language;
}

/** In a worker, has the texts be said as the page says them. To be called before the worker listens for
 * anything itself. */
export function speakAsThePage(): void {
  addEventListener("message", (e: MessageEvent<Speak | { op?: string } | null>) => {
    if (e.data?.op !== "speak") return;
    e.stopImmediatePropagation();
    kept[KEPT] = (e.data as Speak).language;
  });
}

const wordsFor = (english: string): string | Forms | undefined => {
  const texts = spoken()?.texts;
  // One still to be filled in is blank.
  return (texts && Object.hasOwn(texts, english) && texts[english]) || undefined;
};

/** The words for a text whose English is only known as the page runs, such as one that `trMark` marked. */
export function of(said: string | Marked): string {
  const english = said as string;
  const words = wordsFor(english);
  return (typeof words === "object" ? words.other : words) || english;
}

/** The names in braces in a text. */
type Names<S extends string> = S extends `${string}{${infer N}}${infer R}` ? N | Names<R> : never;
type With<S extends string> = Readonly<Record<Names<S>, string | number>>;
/** What the page puts into a text: something for each of its names, and nothing for one without any. */
type Given<S extends string> = [Names<S>] extends [never] ? [] : [given: With<S>];
/** English that stands in the code as it is, for the list of texts to be made from that. */
type Literal<S extends string> = string extends S ? never : S;

const filled = (text: string, given: Readonly<Record<string, string | number>> = {}): string =>
  text.replace(/\{(\w+)\}/g, (_, name: string) => String(given[name] ?? ""));

/** A text for the reader, by its English: `tr("Save")`, or with parts that the page puts in,
 * `tr("Couldn't read {file}: {why}", { file, why })`. A whole sentence at a time: another language
 * orders it otherwise. */
export const tr = <S extends string>(english: Literal<S>, ...[given]: Given<S>): string => (given ? filled(of(english), given) : of(english));

/** As `tr`, for a word or two used in more than one sense: `trIn("a level", "Low")`. A language has it
 * under both, as `a level|Low`. */
export function trIn<S extends string>(sense: Literal<S>, english: string): string {
  const words = wordsFor(`${sense}|${english}`);
  return typeof words === "string" ? words : english;
}

let rules: readonly [Language, Intl.PluralRules] | null = null;

/** As `tr`, for a text that counts `n`, with its English for one and for any other number, which is what a
 * language has it under: `trN(n, "{n} note", "{n} notes", { n: grouped(n) })`. Once where English has it the
 * same for both, `trN(n, "{n} hidden", { n })`. */
export function trN<S extends string>(n: number, both: Literal<S>, given: With<S>): string;
export function trN<S extends string>(n: number, one: string, other: Literal<S>, ...[given]: Given<S>): string;
export function trN(n: number, one: string, second: string | Readonly<Record<string, string | number>>, third?: Readonly<Record<string, string | number>>): string {
  const [other, given] = typeof second === "string" ? [second, third] : [one, second];
  const words = wordsFor(other);
  const english = n === 1 ? one : other;
  if (words === undefined) return filled(english, given);
  if (typeof words === "string") return filled(words, given);
  const language = spoken()!;
  if (rules?.[0] !== language) rules = [language, new Intl.PluralRules(language.language || undefined)];
  return filled(words[rules[1].select(n)] || words.other || english, given);
}

/** Each word that `trN` may give for `one` and `other`, for a view that keeps the widest's room. */
export function countForms(one: string, other: string): readonly string[] {
  const words = wordsFor(other);
  if (words === undefined) return [one, other];
  return typeof words === "string" ? [words] : Object.values(words).filter((word) => word);
}

/** As `of`, for a text whose parts are looked for by their names: in English where the language's words
 * lack one. */
function withAll(english: string): string {
  const words = of(english);
  return (english.match(/\{\w+\}/g) ?? []).every((name) => words.includes(name)) ? words : english;
}

/** The parts of a text whose names stand for more than words, such as an element, in the order that the
 * language has them. */
export function trParts<S extends string>(english: Literal<S>): ({ readonly text: string } | { readonly name: Names<S> })[] {
  const parts = withAll(english).split(/\{(\w+)\}/);
  return parts.map((part, i) => (i % 2 === 1 ? { name: part as Names<S> } : { text: part })).filter((part) => !("text" in part && part.text === ""));
}

/** What the parts of a text say before the one called `name` and after it, each other one as `given` has it:
 * for a figure that is drawn in a look of its own. */
export function eitherSide<N extends string, F extends N>(parts: readonly ({ readonly text: string } | { readonly name: N })[], name: F, given?: Readonly<Record<Exclude<N, F>, string>>): readonly [string, string] {
  const sides: [string, string] = ["", ""];
  let after: 0 | 1 = 0;
  for (const part of parts) {
    if ("text" in part) sides[after] += part.text;
    else if (part.name === name) after = 1;
    else sides[after] += (given as Readonly<Record<string, string>> | undefined)?.[part.name] ?? "";
  }
  return sides;
}

declare const MARKED: unique symbol;
/** English that `of` has yet to say: no text for the page, so that one that nothing says doesn't build. */
export interface Marked { readonly [MARKED]: true }

/** Marks English that is said later, by `of`, as a table's. */
export const trMark = <S extends string>(english: Literal<S>): Marked => english as unknown as Marked;
/** The same for English that is a key too: it is as it stands. */
export const trKey = <S extends string>(english: Literal<S>): S => english;
/** What `trMark` marked, for what isn't said to the reader. */
export const englishOf = (marked: Marked): string => marked as unknown as string;

const SAID = ["title", "aria-label", "aria-roledescription", "placeholder"] as const;

/** Has the markup under `root`, as it stands in a file, say its texts. An element with `data-tr` says all
 * that is in it as one, each element among its words by the name that its own `data-tr` gives:
 * `<p data-tr>With <kbd data-tr="shift">Shift</kbd> it zooms</p>` is "With {shift} it zooms". */
export function trMarkup(root: ParentNode): void {
  if (!spoken()) return;
  for (const e of root.querySelectorAll<HTMLElement>('[data-tr=""]')) {
    const inside = new Map([...e.children].map((c) => [`{${(c as HTMLElement).dataset.tr}}`, c]));
    const english = [...e.childNodes].map((n) => (n instanceof HTMLElement ? `{${n.dataset.tr}}` : n.textContent)).join("");
    const words = withAll(english.trim().replace(/\s+/g, " "));
    e.replaceChildren(...words.split(/(\{\w+\})/).map((part) => inside.get(part) ?? part));
  }
  for (const e of root.querySelectorAll("*")) {
    if (e instanceof HTMLStyleElement) continue;
    for (const name of SAID) {
      const says = e.getAttribute(name);
      if (says) e.setAttribute(name, of(says));
    }
    if (e.getAttribute("data-tr") === "") continue;
    for (const n of e.childNodes) {
      const says = n instanceof Text ? n.data.trim() : "";
      if (says) (n as Text).data = (n as Text).data.replace(says, () => of(says));
    }
  }
}
