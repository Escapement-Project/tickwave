// The Open page's annotation editor. It edits the hand-written file of a recording's sidecar in
// place through the Rust core (convert-wasm's editAnnotations), which keeps the file's comments,
// order and layout: the file beside the recording, or the one the recording bundles. A change is
// kept only once the sidecar checks, as `tickwave annotations check` checks it, so the text in hand
// always does. A reader's change of the view's decoders goes into
// the file's `[[decode]]` tables the same way. The page's Save control saves the file: back where
// `tickwave open` serves it, or as a download.

import { bundledSidecar, readSidecar, type Annotation, type RecordingInfo, type Role, type TickwaveView } from "tickwave";
import type { Analysis } from "../web/src/annotations.ts";
import type { Edit, Fields, FromWorker, HandAnnotation, ToWorker } from "../web/src/convert/protocol.ts";
import { fileNameOf } from "../web/src/names.ts";
import { formatInterval } from "../web/src/readouts.ts";
import { readingStep } from "../web/src/source.ts";
import { CHANGING } from "../web/src/elements/changing.ts";
import { Menu, Picker, type Choice } from "../web/src/elements/menu.ts";
import type { Note } from "./carry.ts";
import { idFrom, shifted, timeText } from "./editor-fields.ts";

/** Where a recording's sidecar comes from, and where it goes. */
export interface Sidecar {
  /** The recording's address, as the view has it. */
  src: string;
  /** The recording's file name: `recording` in a new sidecar, and the name of one to download. */
  recording: string;
  /** The sidecar's address, or null when the recording came without one. */
  annotations: string | null;
  /** The hand-written file of a sidecar opened from this computer. */
  file: File | null;
  /** Where `tickwave open` takes the file back, or null: the page downloads it. */
  save: string | null;
  /** While the view shapes: the ticks a note on `channels` is drawn moved by, its channel's move
   * where it is on one. The form shows a note where it is drawn; the file holds it unmoved. */
  moved?: (channels: readonly string[]) => number;
  /** The notes go into the recording Save writes, not into a file of their own. */
  held?: boolean;
  /** `file` was written here and is saved nowhere: the editor reads it at once. */
  written?: boolean;
  /** The page's Save puts the file in the recording it saves. */
  pageSaves?: boolean;
  /** Where the page holds the recording as it came: saves it with the file in it, which the editor's
   * button does, the file alone in its menu. */
  bundle?: () => void;
}

export interface Editor {
  /** Whether there are changes not yet saved or downloaded; with `held`, whether there are notes. */
  readonly unsaved: boolean;
  /** The hand-written file as edited; null until the editor has read it. */
  readonly text: string | null;
  /** The hand-written file's notes, each with its ticks as the file holds them. */
  notes(): Note[];
  /** The file's `[[decode]]` tables, which take the view's decoders as the reader changes them. */
  tables(): readonly Analysis[];
  /** Puts `tables` in place of the file's decoders, which the view then runs. Where they can't go
   * in, the line beside Edit annotations says why. */
  decode(tables: readonly Analysis[]): Promise<void>;
  /** The file's notes, and its notes and `[[decode]]` tables as last saved, none of either where it
   * never was; null until the editor has read it. */
  readonly standing: { readonly notes: readonly HandAnnotation[]; readonly saved: { readonly notes: readonly HandAnnotation[]; readonly tables: readonly Analysis[] } } | null;
  /** The view's shape changed: the list and the form show the notes where they are now drawn. */
  shaped(): void;
  /** The file's name. */
  readonly name: string;
  /** The page saved `text`, the file as `read` gave it, in the recording it names `recording`. */
  bundled(text: string, recording: string): void;
  /** Resolves once every change the reader has made, of the notes or of the view's decoders, is in
   * the file or refused. The first waits for the file to be read, and for the worker that edits it. */
  settled(): Promise<void>;
  /** Downloads the hand-written file alone. */
  download(): void;
  /** The hand-written file's text once `settled`, reading it first where the editor hasn't; null
   * where it can't. */
  read(): Promise<string | null>;
  /** Puts the editor away for another recording. */
  close(): void;
}

const byId = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

/** The worker that edits: the converter's, kept for edits and a filtered list's rankings only.
 * One request at a time. */
class EditWorker {
  #worker: Worker | null = null;
  #queue: Promise<unknown> = Promise.resolve();

  run(text: string, edit: Edit | null): Promise<{ text: string; hand: HandAnnotation[] }> {
    return this.#ask({ op: "edit", text, edit }, (m) => (m.op === "edited" ? { text: m.text, hand: m.hand } : undefined));
  }

  /** `choices` ranked against `typed`, as the viewer's filtered lists rank theirs. */
  rank(typed: string, choices: string[]): Promise<{ order: number[]; matched: number[][] }> {
    return this.#ask({ op: "rank", typed, choices }, (m) => (m.op === "ranked" ? { order: m.order, matched: m.matched } : undefined));
  }

  #ask<T>(message: ToWorker, answer: (m: FromWorker) => T | undefined): Promise<T> {
    const next = this.#queue.then(
      () =>
        new Promise<T>((resolve, reject) => {
          this.#worker ??= new Worker(new URL("./tickwave-convert-worker.js", import.meta.url), { type: "module", name: "tickwave editor" });
          const w = this.#worker;
          w.onmessage = (e: MessageEvent<FromWorker>) => {
            const m = e.data;
            const got = answer(m);
            if (got !== undefined) resolve(got);
            else if (m.op === "failed") reject(new Error(m.message));
          };
          w.onerror = (e) => {
            e.preventDefault();
            this.#worker?.terminate();
            this.#worker = null;
            reject(new Error(e.message || "the editor's worker failed to start"));
          };
          w.postMessage(message);
        }),
    );
    this.#queue = next.catch(() => undefined);
    return next;
  }

  end(): void {
    this.#worker?.terminate();
    this.#worker = null;
  }
}

/** `text`, a sidecar's hand-written file, with `edit` made. */
export async function edited(text: string, edit: Edit): Promise<string> {
  const worker = new EditWorker();
  try {
    return (await worker.run(text, edit)).text;
  } finally {
    worker.end();
  }
}

/** A new hand-written file for the recording named `recording` whose content id is `id`, holding
 * `notes` and `tables` in order. */
export async function newSidecar(recording: string, id: string, notes: readonly Fields[], tables: readonly Analysis[]): Promise<string> {
  const worker = new EditWorker();
  try {
    let { text } = await worker.run("", { op: "start", recording, recording_id: id });
    for (const [index, fields] of notes.entries()) ({ text } = await worker.run(text, { op: "insert", index, fields }));
    if (tables.length > 0) ({ text } = await worker.run(text, { op: "decode", tables }));
    return text;
  } finally {
    worker.end();
  }
}

/** What the form is on: a note by its key, which a new one has before it is added. */
type Current = { kind: "new"; ref: string | null; key: number } | { kind: "hand"; key: number } | { kind: "generated"; id: string } | null;

/** The editor for the recording `info` shown in `view`: its Edit button opens it. */
export function attachEditor(view: TickwaveView, info: RecordingInfo, sidecar: Sidecar): Editor {
  const toggle = byId<HTMLButtonElement>("edit");
  const state = byId("edit-state");
  const panel = byId("editor");
  const problem = byId("editor-problem");
  const saveButton = byId<HTMLButtonElement>("sidecar-save");
  const nameLine = byId("sidecar-name");
  const form = byId<HTMLFormElement>("note");
  const title = byId("note-title");
  const about = byId("note-about");
  const noteProblem = byId("note-problem");
  const list = byId("notes");
  const f = {
    label: byId<HTMLInputElement>("note-label"),
    id: byId<HTMLInputElement>("note-id"),
    kind: byId<HTMLInputElement>("note-kind"),
    start: byId<HTMLInputElement>("note-start"),
    end: byId<HTMLInputElement>("note-end"),
    text: byId<HTMLTextAreaElement>("note-text"),
    paint: byId<HTMLInputElement>("note-paint"),
    measure: byId<HTMLSelectElement>("note-measure"),
  };
  const apply = byId<HTMLButtonElement>("note-apply");
  const tb = info.timebase;
  const worker = new EditWorker();
  const abort = new AbortController();
  const on = <K extends keyof HTMLElementEventMap>(el: EventTarget, type: K, f: (e: HTMLElementEventMap[K]) => void) =>
    el.addEventListener(type, f as EventListener, { signal: abort.signal });

  /** The hand-written file as edited, and as last saved, downloaded or read. */
  let text: string | null = null;
  let saved: string | null = null;
  /** What `saved` holds. */
  const nothing = { notes: [] as readonly HandAnnotation[], tables: [] as readonly Analysis[] };
  let savedHolds = nothing;
  /** What the text `read` last gave holds, which the reader can have changed by the time it's saved. */
  let readHolds = nothing;
  const holds = () => ({ notes: hand, tables: decodeTables });
  let etag: string | null = null;
  let hand: HandAnnotation[] = [];
  /** A key for each of `hand`, which the note keeps as others are added, moved and deleted: a change
   * finds its note by it once those before it are made. */
  let keys: number[] = [];
  let lastKey = 0;
  let resolved: Annotation[] = [];
  /** The file's `[[decode]]` tables, as it was last read. */
  let decodeTables: readonly Analysis[] = [];
  /** The roles the sidecar declares, for the paint field's list. */
  let roles: readonly Role[] = [];
  let current: Current = null;
  /** Whether the form's note takes a span: one of the hand-written file's of its own, not an alias. */
  let takes = false;
  /** The id field follows the label until it is typed in. */
  let idTyped = false;
  let starting: Promise<boolean> | null = null;
  /** While the sidecar is read, the annotation last named in the view: the editor opens on it. */
  let reading = false;
  let named: string | null = null;
  /** The view's decoders as a reader changed them while the sidecar was read: written in before
   * the view is handed the file, so the view never sees the tables it no longer has. */
  let recipe: string | null = null;
  /** The reader's changes on their way into the file. */
  const taking = new Set<Promise<unknown>>();
  function take<T>(change: Promise<T>): Promise<T> {
    const taken = change.finally(() => taking.delete(taken));
    taking.add(taken);
    return taken;
  }
  const settled = async () => {
    // A change of the view's decoders comes here once the view has made it.
    await view[CHANGING]();
    await Promise.all(taking);
  };
  /** Settles once the last edit asked for is made or refused. */
  let edits: Promise<unknown> = Promise.resolve();

  const at = sidecar.save ?? sidecar.annotations;
  const ownName = sidecar.file?.name ?? ((at && fileNameOf(new URL(at, location.href))) || `${sidecar.recording.replace(/\.tickwave$/i, "")}.annotations.toml`);
  const swap = (button: HTMLElement, second: boolean) => {
    const [a, b] = button.querySelectorAll(".swap > span");
    a.classList.toggle("off", second);
    b.classList.toggle("off", !second);
  };
  const say = (box: HTMLElement, lead: string | null, items: string[] = []) => {
    box.replaceChildren();
    box.hidden = lead === null;
    if (lead === null) return;
    box.append(Object.assign(document.createElement("p"), { textContent: lead }));
    if (items.length > 0) {
      const ul = document.createElement("ul");
      for (const i of items) ul.append(Object.assign(document.createElement("li"), { textContent: i }));
      box.append(ul);
    }
  };
  const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
  /** Where the file's tables can't take the view's, as in a file whose `decode` is an inline
   * array, and why, in the edit's or the check's words: the change stays in the view. */
  const unwritten = (why: readonly string[]) => `The decoders' change can't go into the sidecar: ${why.join("; ")}`;
  /** What the last save said it did, until the next change. */
  let done: string | null = null;
  /** Save puts the file in the recording, whichever Save it is. */
  const bundling = sidecar.bundle;
  const inRecording = sidecar.pageSaves === true || bundling !== undefined;
  // A new file reads as one not saved yet until its first save, not as one with changes.
  const showState = () => {
    const changed = inRecording ? "Changes not saved: Save puts them in the recording" : saved === null ? "New sidecar, not saved yet" : "Changes not saved";
    state.textContent = text === null || sidecar.held ? "" : !differs() ? (done ?? "") : changed;
  };
  /** A new file that holds nothing yet. */
  const blank = () => saved === null && hand.length === 0 && decodeTables.length === 0;
  const differs = () => text !== null && (sidecar.held ? hand.length > 0 || decodeTables.length > 0 : text !== saved && !(inRecording && blank()));
  const unsaved = () => taking.size > 0 || differs();
  const warnOnLeave = (e: BeforeUnloadEvent) => {
    if (unsaved()) e.preventDefault();
  };
  /** The ticks a note on `channels` is drawn moved by. */
  const moved = (channels: readonly string[] | null | undefined) => sidecar.moved?.(channels ?? []) ?? 0;
  /** The move of the channels the form ticks, as its times were last written: they say where the
   * note is drawn, so a move of those channels moves them too. */
  let formMoved = 0;
  on(window, "beforeunload" as keyof HTMLElementEventMap, warnOnLeave as (e: Event) => void);

  saveButton.textContent = bundling ? `Save ${sidecar.recording}` : sidecar.save ? "Save the sidecar" : "Download the sidecar";
  // The page's own Save, over the view, puts the notes in the recording it writes.
  const pages = sidecar.held === true || sidecar.pageSaves === true;
  saveButton.hidden = pages;
  const others = bundling ? new Menu("sidecar", "More ways to save the notes", () => [{ label: "Download the sidecar", run: () => void save() }], () => null) : null;
  if (others) {
    others.button.textContent = "▾";
    others.button.classList.add("button");
  }
  byId("sidecar-more").replaceChildren(...(others ? [others.button, others.list] : []));
  nameLine.textContent = pages ? "Save puts the notes in the recording it writes." : bundling ? "with the notes in it" : sidecar.save ? `to ${ownName}, beside the recording` : `as ${ownName}`;

  /** Reads the file to edit, or starts one. */
  async function start(): Promise<boolean> {
    state.textContent = "Reading the sidecar";
    reading = true;
    try {
      let from: string | null = null;
      if (sidecar.save && sidecar.annotations) {
        const r = await fetch(sidecar.save, { cache: "no-store" });
        if (!r.ok) throw new Error(`${ownName} didn't arrive: the server answered ${r.status}`);
        etag = r.headers.get("ETag");
        from = await r.text();
      } else if (sidecar.annotations) {
        const r = await fetch(sidecar.annotations);
        if (!r.ok) throw new Error(`${ownName} didn't arrive: the server answered ${r.status}`);
        from = await r.text();
      } else if (sidecar.file) from = await sidecar.file.text();
      // A recording that carries its sidecar: its hand-written file, whose includes it carries too.
      const bundled = from === null && info.bundled === true ? await bundledSidecar(sidecar.src) : null;
      if (bundled) from = bundled.text;
      if (from === null) {
        if (!info.contentId) throw new Error("the recording states no content id for a sidecar to pin");
        from = (await worker.run("", { op: "start", recording: sidecar.recording, recording_id: info.contentId })).text;
      }
      const read = await worker.run(from, null);
      const whole = await readSidecar(sidecar.src, read.text, sidecar.annotations);
      [resolved, roles, decodeTables] = [whole.annotations, whole.roles, whole.analyses ?? []];
      text = read.text;
      // A new file is a change until it is saved; one read from its place or the bundle is not.
      saved = (sidecar.annotations || sidecar.file || bundled) && !sidecar.written ? read.text : null;
      hand = read.hand;
      keys = hand.map(() => ++lastKey);
      savedHolds = saved === null ? nothing : holds();
    } catch (e) {
      // Said beside the button: the panel stays closed.
      state.textContent = `The sidecar can't be edited here: ${message(e)}`;
      reading = false;
      named = null;
      return false;
    }
    reading = false;
    const tables = recipe;
    recipe = null;
    const unwrittenWhy = await takeRecipe(tables);
    view.annotationsText = text;
    edit(null);
    if (named !== null) choose(named);
    named = null;
    showState();
    if (unwrittenWhy) state.textContent = unwritten(unwrittenWhy);
    return true;
  }

  /** The editor on annotation `id`, picked on the plot, where the sidecar holds it. The form takes
   * the focus where its first field is in sight: going to it would take the plot out of sight.
   * Whether it is. */
  function choose(id: string): boolean {
    const { top, bottom } = f.label.getBoundingClientRect();
    const seen = top >= 0 && bottom <= innerHeight;
    const a = resolved.find((x) => x.id === id);
    if (a) edit(a.source === null ? { kind: "hand", key: keys[hand.findIndex((h) => h.id === a.id)] } : { kind: "generated", id: a.id }, seen);
    return seen;
  }

  /** The view's decoders as a reader changed them, into the file's `[[decode]]` tables: null where
   * they went in, else why not, which the line beside Edit annotations says. Where the file isn't
   * read yet, reading it writes them in and says so itself. */
  async function takeRecipe(tables: string | null): Promise<readonly string[] | null> {
    if (tables === null) return null;
    if (text === null) {
      recipe = tables;
      starting ??= start();
      if (!(await starting)) starting = null;
      return null;
    }
    const refused = await attempt(() => ({ op: "decode", recipe: tables }));
    if (refused) state.textContent = unwritten(refused.why);
    return refused?.why ?? null;
  }

  /** Applies `edit`, as `attempt` does, saying why not under the note's form where it can't. */
  async function change(edit: () => Edit | null, key?: number): Promise<boolean> {
    if (text === null) return false;
    say(noteProblem, null);
    const refused = await take(attempt(edit, key));
    if (refused?.checked) say(noteProblem, "The sidecar wouldn't check with that change:", [...refused.why]);
    else if (refused) say(noteProblem, `That change can't be made: ${refused.why.join("; ")}`);
    return refused === null;
  }

  type Refused = { checked: boolean; why: readonly string[] };

  /** Applies the edit `edit` gives, once those before it are made or refused, to the file they left;
   * it gives null where they left it nothing to do. `key` is a note's that it adds. The file is kept
   * only if the sidecar then checks: null, else why not, as the edit refused it, or as the check
   * refused the file it made (`checked`). */
  function attempt(edit: () => Edit | null, key?: number): Promise<Refused | null> {
    const made = edits.then(() => {
      const e = edit();
      return e && text !== null ? make(text, e, key) : null;
    });
    edits = made.catch(() => undefined);
    return made;
  }

  async function make(from: string, edit: Edit, key = ++lastKey): Promise<Refused | null> {
    let next: { text: string; hand: HandAnnotation[] };
    let list: Annotation[];
    let declared: readonly Role[];
    let read: readonly Analysis[];
    try {
      next = await worker.run(from, edit);
    } catch (e) {
      return { checked: false, why: [message(e)] };
    }
    try {
      const whole = await readSidecar(sidecar.src, next.text, sidecar.annotations);
      [list, declared, read] = [whole.annotations, whole.roles, whole.analyses ?? []];
    } catch (e) {
      return { checked: true, why: message(e).split("\n").filter(Boolean) };
    }
    text = next.text;
    hand = next.hand;
    if (edit.op === "insert") keys.splice(edit.index, 0, key);
    else if (edit.op === "remove") keys.splice(edit.index, 1);
    else if (edit.op === "move") keys.splice(edit.to, 0, ...keys.splice(edit.from, 1));
    done = null;
    resolved = list;
    roles = declared;
    decodeTables = read;
    view.annotationsText = text;
    renderList();
    showState();
    return null;
  }

  /** Each annotation, in sidecar order: the hand-written file's, then each generator's. */
  function renderList(): void {
    const handIds = hand.map((h) => h.id);
    const items = resolved.map((a) => {
      const li = document.createElement("li");
      const index = a.source === null ? handIds.indexOf(a.id) : -1;
      const key = keys[index];
      const pick = Object.assign(document.createElement("button"), { type: "button", className: "pick" });
      const isCurrent = (current?.kind === "hand" && current.key === key) || (current?.kind === "generated" && current.id === a.id);
      pick.setAttribute("aria-current", String(isCurrent));
      const d = moved(a.channels);
      const at = (tick: number) => formatInterval(tick + d, tb, readingStep(info));
      const when = a.end === null ? at(a.start) : `${at(a.start)} to ${at(a.end)}`;
      pick.append(
        Object.assign(document.createElement("span"), { className: "what", textContent: [a.id, a.kind, a.label].filter(Boolean).join(" · ") }),
        Object.assign(document.createElement("span"), { className: "when", textContent: when }),
      );
      const named = a.source === null ? null : resolved.find((x) => x.ref === a.id);
      const from = a.source === null ? (a.ref ? `names ${a.ref}` : null) : `from ${a.source}${named ? `, named ${named.id}` : ""}`;
      if (from) pick.append(Object.assign(document.createElement("span"), { className: "from", textContent: from }));
      pick.addEventListener("click", () => {
        void view.show(a.id);
        if (a.source === null) edit({ kind: "hand", key });
        else edit({ kind: "generated", id: a.id });
      });
      li.append(pick);
      if (index >= 0) {
        for (const [glyph, by, label] of [
          ["↑", -1, "Move up"],
          ["↓", 1, "Move down"],
        ] as const) {
          const b = Object.assign(document.createElement("button"), { type: "button", className: "move", textContent: glyph });
          b.setAttribute("aria-label", `${label}: ${a.id}`);
          b.disabled = index + by < 0 || index + by >= hand.length;
          b.addEventListener("click", async () => {
            const move = (): Edit | null => {
              const from = keys.indexOf(key);
              return from < 0 || keys[from + by] === undefined ? null : { op: "move", from, to: from + by };
            };
            if (await change(move)) list.querySelectorAll<HTMLButtonElement>(".move")[2 * keys.indexOf(key) + (by < 0 ? 0 : 1)]?.focus();
          });
          li.append(b);
        }
      }
      return li;
    });
    list.replaceChildren(...items);
    const kinds = byId("note-kinds");
    kinds.replaceChildren(...[...new Set(resolved.map((a) => a.kind).filter((k): k is string => !!k))].map((k) => Object.assign(document.createElement("option"), { value: k })));
    // The roles the sidecar declares, in its order. A paint must name one: the check refuses any
    // other, as it refuses any change that breaks a rule.
    byId("note-paints").replaceChildren(...roles.map((r) => Object.assign(document.createElement("option"), { value: r.name, label: r.label })));
  }

  /** The channels the form's note is on, in the recording's order; none for every channel. */
  let chosen = new Set<string>();
  const names = info.channels.map((c) => c.name);
  const ticked = () => names.filter((n) => chosen.has(n));
  const EVERY = "Every channel";
  /** The Channels button's words: every channel, the one chosen, or how many. */
  const sayChosen = () => {
    const n = chosen.size;
    const many = (k: number) => `${k} channels`;
    channels.say(n === 0 ? EVERY : n === 1 ? ticked()[0] : many(n), [EVERY, ...names, many(names.length)]);
  };
  const channels = new Picker(
    "note-channels",
    "Channels",
    async (typed) => {
      const ranked = await worker.rank(typed, names).catch(() => ({ order: names.map((_, k) => k), matched: names.map(() => []) }));
      return ranked.order.map((k, i): Choice => ({ id: names[k], label: names[k], matched: ranked.matched[i], checked: chosen.has(names[k]) }));
    },
    (c) => {
      if (chosen.has(c.id)) chosen.delete(c.id);
      else chosen.add(c.id);
      // Chosen otherwise, the times still say where the note is to be drawn.
      formMoved = moved(ticked());
      sayChosen();
    },
    () => null,
    true,
  );
  channels.button.classList.add("button");
  channels.button.setAttribute("aria-labelledby", "note-channels-label");
  byId("note-channels").replaceChildren(channels.button, channels.list);
  /** What a note can measure: a rate, a period or a duration of one of the recording's digital
   * channels, each one choice. */
  const MEASURES = ["rate", "period", "duration"] as const;
  f.measure.replaceChildren(
    Object.assign(document.createElement("option"), { value: "", textContent: "none" }),
    ...info.channels
      .filter((c) => c.kind === "digital")
      .flatMap((c) => MEASURES.map((what) => Object.assign(document.createElement("option"), { value: JSON.stringify([what, c.name]), textContent: `${what} of ${c.name}` }))),
  );

  /** The time field's value for the file: ticks when it is a whole number, else the text. */
  const time = (v: string): string | number | undefined => {
    const t = v.trim();
    if (t === "") return undefined;
    return /^\d+$/.test(t) ? Number(t) : t;
  };
  const asText = (v: unknown) => (v === undefined || v === null ? "" : String(v));

  /** What each of the form's controls holds, and the move its times are written with. */
  const controls = () => ({
    id: f.id.value,
    start: f.start.value,
    end: f.end.value,
    channels: JSON.stringify(ticked()),
    label: f.label.value,
    kind: f.kind.value,
    text: f.text.value,
    paint: f.paint.value,
    measure: f.measure.value,
    moved: moved(ticked()),
  });
  /** The controls as the form opened on its note. A control can't always show what its field holds,
   * so a field is the reader's change only where its control no longer says this. */
  let opened = controls();

  /** Whether the form is on the note `key` still. */
  const onNote = (key: number) => current !== null && current.kind !== "generated" && current.key === key;

  /** The form on `what`: a new annotation, one of the hand-written file's, a generator's (to read
   * and to name), or none. It keeps its height in every case, so nothing under it moves. Its label
   * takes the focus where `focus`. */
  function edit(what: Current, focus = true): void {
    current = what;
    say(noteProblem, null);
    idTyped = what?.kind !== "new";
    const generated = what?.kind === "generated" ? resolved.find((a) => a.id === what.id) : undefined;
    const raw: HandAnnotation | undefined = what?.kind === "hand" ? hand[keys.indexOf(what.key)] : undefined;
    const ref = what?.kind === "new" ? what.ref : (raw?.ref ?? null);
    /** What an alias takes from the annotation it names, or what a generator wrote. */
    const shown = generated ?? (ref ? resolved.find((a) => a.id === ref) : undefined);
    const editable = what !== null && what.kind !== "generated";
    for (const el of [f.label, f.id, f.kind, f.text, f.paint, f.measure]) el.disabled = !editable;
    for (const el of [f.start, f.end, channels.button]) el.disabled = !editable || ref !== null;
    takes = editable && ref === null;
    apply.disabled = !editable;
    swap(apply, what?.kind === "hand");
    renderList();

    const field = (k: "label" | "id" | "kind" | "text" | "paint") => asText(generated ? generated[k] : raw?.[k]);
    f.label.value = field("label");
    f.id.value = field("id");
    f.kind.value = field("kind");
    f.text.value = field("text");
    f.paint.value = field("paint");
    const measure = generated?.measure ?? raw?.measure;
    const measured = measure ? JSON.stringify([measure.what, measure.channel]) : "";
    // One that isn't offered, as a later version's, is listed while the form is on its note.
    f.measure.querySelector("[data-own]")?.remove();
    if (measure && ![...f.measure.options].some((o) => o.value === measured)) {
      const own = Object.assign(document.createElement("option"), { value: measured, textContent: [measure.what, measure.channel].filter(Boolean).join(" of ") });
      own.dataset.own = "";
      f.measure.append(own);
    }
    f.measure.value = measured;
    // An alias of a generated annotation may be on channels of its own.
    const on = raw?.channels ?? shown?.channels ?? [];
    const d = moved(on);
    f.start.value = shown ? String(timeText(shown.start + d, tb)) : asText(shifted(raw?.start, d, tb));
    f.end.value = shown ? (shown.end === null ? "" : String(timeText(shown.end + d, tb))) : asText(shifted(raw?.end, d, tb));
    chosen = new Set(on);
    sayChosen();
    formMoved = moved(ticked());
    opened = controls();
    // An alias takes any field it leaves out from the annotation it names: shown, not written. One
    // the file gives as empty is empty.
    const inherited = ref ? shown : undefined;
    for (const k of ["label", "kind", "text"] as const) f[k].placeholder = (raw?.[k] !== "" && inherited?.[k]) || "";

    const note = what === null ? "none" : generated ? "generated" : ref ? "alias" : "own";
    for (const s of about.querySelectorAll<HTMLElement>("[data-about]")) s.classList.toggle("off", s.dataset.about !== note);
    if (what === null) {
      title.textContent = "No annotation chosen";
      return;
    }
    if (generated) {
      title.textContent = generated.id;
      return;
    }
    title.textContent = what.kind === "new" ? (ref ? `A name for ${ref}` : "New annotation") : asText(raw?.id);
    if (what.kind === "new") {
      if (!ref && !takeSpan()) {
        edit(null);
        say(problem, "Select a span first, by dragging along the time axis, or place cursor A with a click.");
        return;
      }
      f.id.value = idFrom(f.label.value || f.label.placeholder || f.kind.value, new Set(resolved.map((a) => a.id)));
    }
    say(problem, null);
    if (focus) f.label.focus();
  }

  /** The selection's span, else the one between the cursors, or a point at cursor A, into the time
   * fields. False when there is none. */
  function takeSpan(): boolean {
    const { a, b } = view.cursors;
    const s = view.selection ?? (a !== null && b !== null && a !== b ? { start: Math.min(a, b), end: Math.max(a, b) } : null);
    if (s) {
      f.start.value = String(timeText(s.start, tb));
      f.end.value = String(timeText(s.end, tb));
    } else if (a !== null) {
      f.start.value = String(timeText(a, tb));
      f.end.value = "";
    } else return false;
    formMoved = moved(ticked());
    return true;
  }

  /** The form as the file's fields. */
  function fields(): Fields {
    const out: Fields = { id: f.id.value.trim() };
    const ref = current?.kind === "new" ? current.ref : current?.kind === "hand" ? (hand[keys.indexOf(current.key)]?.ref ?? null) : null;
    if (!ref) {
      const channels = ticked();
      // Where it is drawn, less the move the file doesn't hold.
      const d = -moved(channels);
      const start = shifted(time(f.start.value), d, tb);
      const end = shifted(time(f.end.value), d, tb);
      if (start !== undefined) out.start = start;
      if (end !== undefined) out.end = end;
      if (channels.length > 0) out.channels = channels;
    }
    for (const k of ["label", "kind", "text", "paint"] as const) {
      const v = (k === "text" ? f.text.value : f[k].value).trim();
      if (v) out[k] = v;
    }
    if (f.measure.value) {
      const [what, channel] = JSON.parse(f.measure.value) as [string, string];
      out.measure = { channel, what };
    }
    if (ref) out.ref = ref;
    return out;
  }

  /** What the reader changed of the note the form is on, as an edit of it: the fields to set, and
   * those to take out. */
  function changes(): { fields: Partial<Fields>; remove: string[] } {
    const now = controls();
    const all = fields();
    const changed = (["id", "start", "end", "channels", "label", "kind", "text", "paint", "measure"] as const).filter(
      (k) => now[k] !== opened[k] || ((k === "start" || k === "end") && now.moved !== opened.moved),
    );
    return { fields: Object.fromEntries(changed.map((k) => [k, all[k]])), remove: changed.filter((k) => all[k] === undefined) };
  }

  on(f.label, "input", () => {
    if (current?.kind === "new" && !idTyped) f.id.value = idFrom(f.label.value || f.label.placeholder || f.kind.value, new Set(resolved.map((a) => a.id)));
  });
  on(f.id, "input", () => (idTyped = true));
  const more = new Menu(
    "note",
    "More for the annotation",
    () => [
      {
        label: "Take the selection",
        disabled: !takes,
        run: () => {
          if (!takeSpan()) say(noteProblem, "There's no selection or cursor A to take: drag along the time axis, or click to place cursor A.");
        },
      },
      { label: "Name it", disabled: current?.kind !== "generated", run: () => current?.kind === "generated" && edit({ kind: "new", ref: current.id, key: ++lastKey }) },
      {
        label: "Delete",
        disabled: current?.kind !== "hand",
        run: async () => {
          if (current?.kind !== "hand") return;
          const { key } = current;
          if ((await change(() => (keys.includes(key) ? { op: "remove", index: keys.indexOf(key) } : null))) && onNote(key)) edit(null);
        },
      },
    ],
    () => null,
  );
  more.button.classList.add("button");
  byId("note-more").replaceChildren(more.button, more.list);
  on(form, "submit", async (e) => {
    e.preventDefault();
    const c = current;
    if (c === null || c.kind === "generated") return;
    // The change lands after the worker answers: the label takes the focus only where the reader is
    // still in the form, or nowhere, not wherever they have gone since.
    const stayed = () => {
      const here = document.activeElement;
      return here === null || here === document.body || form.contains(here);
    };
    const { key } = c;
    const [all, changed] = [fields(), changes()];
    const press = (): Edit | null => {
      const index = keys.indexOf(key);
      // Pressed again before the first press had added it, it changes the note added.
      if (index >= 0) return { op: "change", index, ...changed };
      return c.kind === "new" ? { op: "insert", index: hand.length, fields: all } : null;
    };
    if ((await change(press, key)) && onNote(key)) edit({ kind: "hand", key }, stayed());
  });
  on(byId("note-new"), "click", () => edit({ kind: "new", ref: null, key: ++lastKey }));
  on(view, "tickwave-recipe" as keyof HTMLElementEventMap, ((e: CustomEvent<{ recipe: string | null }>) => {
    void take(takeRecipe(e.detail.recipe));
  }) as (e: Event) => void);
  on(view, "tickwave-annotation" as keyof HTMLElementEventMap, ((e: CustomEvent<{ id: string }>) => {
    if (reading) named = e.detail.id;
    else if (panel.hidden || !choose(e.detail.id)) return;
    // The form in sight has the note's text, so the view's panel stays put away.
    e.preventDefault();
  }) as (e: Event) => void);

  /** Saves the file: back where `tickwave open` serves it, else as a download. */
  async function save(): Promise<void> {
    if (text === null) {
      starting ??= start();
      if (!(await starting)) {
        starting = null;
        return;
      }
    }
    await settled();
    if (text === null) return;
    say(problem, null);
    const body = text;
    const held = holds();
    if (!sidecar.save) {
      const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(new Blob([body], { type: "application/toml" })), download: ownName });
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 0);
      [saved, savedHolds] = [body, held];
      done = `Downloaded ${ownName}`;
      showState();
      return;
    }
    let r: Response;
    try {
      r = await fetch(sidecar.save, {
        method: "PUT",
        headers: { "Content-Type": "application/toml", ...(etag ? { "If-Match": etag } : { "If-None-Match": "*" }) },
        body,
      });
    } catch (e) {
      say(problem, `${ownName} wasn't saved: the server gave no answer, so tickwave open may have stopped (${message(e)}).`);
      return;
    }
    if (r.ok) {
      etag = r.headers.get("ETag");
      [saved, savedHolds] = [body, held];
      done = `Saved ${ownName}`;
      showState();
      if (!sidecar.annotations) {
        // The file is there now: the address names it, so the page opens with it again.
        sidecar.annotations = sidecar.save;
        const q = new URLSearchParams(location.search);
        q.set("annotations", sidecar.save);
        history.replaceState(null, "", `?${q.toString().replace(/&?local=(?=&|$)/, "")}&local`);
      }
      return;
    }
    const why = (await r.text()).trim();
    if (r.status === 412) say(problem, `${ownName} changed on disk since this page read it, so it wasn't saved over. Download your version to compare, or reload the page to edit the one on disk.`);
    else if (r.status === 400) say(problem, `${ownName} wasn't saved: it doesn't check.`, why.split("\n").filter(Boolean));
    else say(problem, `${ownName} wasn't saved: the server answered ${r.status}${why ? `: ${why}` : ""}.`);
  }

  on(saveButton, "click", () => (bundling ? bundling() : void save()));

  on(toggle, "click", async () => {
    const opening = panel.hidden === true;
    if (opening) {
      starting ??= start();
      if (!(await starting)) {
        starting = null;
        return;
      }
    }
    panel.hidden = !opening;
    toggle.setAttribute("aria-expanded", String(opening));
    swap(toggle, opening);
  });

  toggle.hidden = false;
  panel.hidden = true;
  toggle.setAttribute("aria-expanded", "false");
  swap(toggle, false);
  list.replaceChildren();
  say(problem, null);
  state.textContent = "";
  if (sidecar.written) starting = start();

  return {
    get unsaved() {
      return unsaved();
    },
    get text() {
      return text;
    },
    get name() {
      return ownName;
    },
    get standing() {
      return text === null ? null : { notes: hand, saved: savedHolds };
    },
    bundled(kept, recording) {
      [saved, savedHolds] = [kept, readHolds];
      done = text === kept ? `Saved in ${recording}` : null;
      showState();
    },
    download() {
      void save();
    },
    settled,
    async read() {
      if (text === null) {
        starting ??= start();
        if (!(await starting)) starting = null;
      }
      await settled();
      readHolds = holds();
      return text;
    },
    async decode(tables) {
      if (text === null) {
        starting ??= start();
        if (!(await starting)) starting = null;
      }
      if (text === null) return;
      const refused = await take(attempt(() => ({ op: "decode", tables })));
      if (refused) state.textContent = unwritten(refused.why);
    },
    shaped() {
      if (text === null) return;
      renderList();
      if (current?.kind === "generated") return edit(current);
      const d = moved(ticked()) - formMoved;
      if (current === null || d === 0) return;
      const later = (v: string) => asText(shifted(time(v), d, tb));
      [f.start.value, f.end.value] = [later(f.start.value), later(f.end.value)];
      opened = { ...opened, start: later(opened.start), end: later(opened.end), moved: opened.moved + d };
      formMoved += d;
    },
    tables() {
      return decodeTables;
    },
    notes() {
      const own = new Map(resolved.filter((a) => a.source === null).map((a) => [a.id, a]));
      return hand.flatMap((h) => {
        const a = own.get(h.id);
        if (h.ref !== undefined) return [{ fields: h, start: 0, end: null, channels: null }];
        return a ? [{ fields: h, start: a.start, end: a.end, channels: a.channels }] : [];
      });
    },
    close() {
      abort.abort();
      channels.close(false);
      more.close(false);
      others?.close(false);
      worker.end();
      panel.hidden = true;
      state.textContent = "";
    },
  };
}
