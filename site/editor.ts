// The Open page's side of the notes: a reader writes them on the view's card (the view's
// writing.ts), and this keeps them in the hand-written file of the recording's sidecar, edited in
// place through the Rust core (convert-wasm's editAnnotations), which keeps the file's comments,
// order and layout: the file beside the recording, or the one the recording bundles. A change is
// kept only once the sidecar checks, as `tickwave annotations check` checks it, so the text in
// hand always does. A reader's change of the view's decoders goes into the file's `[[decode]]`
// tables the same way. The page's Save control saves the file: back where `tickwave open` serves
// it, or as a download.

import { bundledSidecar, readSidecar, type Annotation, type RecordingInfo, type TickwaveView } from "tickwave";
import type { Analysis } from "../web/src/annotations.ts";
import type { Edit, Fields, FromWorker, HandAnnotation, ToWorker } from "../web/src/convert/protocol.ts";
import { fileNameOf } from "../web/src/names.ts";
import { formatInterval } from "../web/src/readouts.ts";
import { readingStep } from "../web/src/source.ts";
import { CHANGING } from "../web/src/elements/changing.ts";
import { Menu } from "../web/src/elements/menu.ts";
import { WRITING, type WrittenNote } from "../web/src/elements/writing.ts";
import type { Note } from "./carry.ts";
import { timeText } from "./editor-fields.ts";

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
   * where it is on one. A note is written where it is drawn; the file holds it unmoved. */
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
  /** Whether there are changes not yet saved or downloaded, a note being written among them; with
   * `held`, whether there are notes. */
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
  /** The view's shape changed: the list shows the notes where they are now drawn. */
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

/** The worker that edits: the converter's, kept for edits only. One request at a time. */
class EditWorker {
  #worker: Worker | null = null;
  #queue: Promise<unknown> = Promise.resolve();

  run(text: string, edit: Edit | null): Promise<{ text: string; hand: HandAnnotation[] }> {
    const next = this.#queue.then(
      () =>
        new Promise<{ text: string; hand: HandAnnotation[] }>((resolve, reject) => {
          this.#worker ??= new Worker(new URL("./tickwave-convert-worker.js", import.meta.url), { type: "module", name: "tickwave editor" });
          const w = this.#worker;
          w.onmessage = (e: MessageEvent<FromWorker>) => {
            const m = e.data;
            if (m.op === "edited") resolve({ text: m.text, hand: m.hand });
            else if (m.op === "failed") reject(new Error(m.message));
          };
          w.onerror = (e) => {
            e.preventDefault();
            this.#worker?.terminate();
            this.#worker = null;
            reject(new Error(e.message || "the editor's worker failed to start"));
          };
          w.postMessage({ op: "edit", text, edit } satisfies ToWorker);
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

/** The editor for the recording `info` shown in `view`: its Edit button opens it. */
export function attachEditor(view: TickwaveView, info: RecordingInfo, sidecar: Sidecar): Editor {
  const toggle = byId<HTMLButtonElement>("edit");
  const state = byId("edit-state");
  const panel = byId("editor");
  const problem = byId("editor-problem");
  const saveButton = byId<HTMLButtonElement>("sidecar-save");
  const nameLine = byId("sidecar-name");
  const list = byId("notes");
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
  let resolved: Annotation[] = [];
  /** The file's `[[decode]]` tables, as it was last read. */
  let decodeTables: readonly Analysis[] = [];
  let starting: Promise<boolean> | null = null;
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
  const unsaved = () => writing.unfinished || taking.size > 0 || differs();
  const warnOnLeave = (e: BeforeUnloadEvent) => {
    if (unsaved()) e.preventDefault();
  };
  /** The ticks a note on `channels` is drawn moved by. */
  const moved = (channels: readonly string[] | null | undefined) => sidecar.moved?.(channels ?? []) ?? 0;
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
      [resolved, decodeTables] = [whole.annotations, whole.analyses ?? []];
      text = read.text;
      // A new file is a change until it is saved; one read from its place or the bundle is not.
      saved = (sidecar.annotations || sidecar.file || bundled) && !sidecar.written ? read.text : null;
      hand = read.hand;
      savedHolds = saved === null ? nothing : holds();
    } catch (e) {
      // Said beside the button: the panel stays closed.
      state.textContent = `The sidecar can't be edited here: ${message(e)}`;
      starting = null;
      return false;
    }
    const tables = recipe;
    recipe = null;
    const unwrittenWhy = await takeRecipe(tables);
    view.annotationsText = text;
    renderList();
    showState();
    if (unwrittenWhy) state.textContent = unwritten(unwrittenWhy);
    return true;
  }

  /** Whether the file is read, reading it first where it isn't. */
  const read = () => (text !== null ? Promise.resolve(true) : (starting ??= start()));

  /** The view's decoders as a reader changed them, into the file's `[[decode]]` tables: null where
   * they went in, else why not, which the line beside Edit annotations says. Where the file isn't
   * read yet, reading it writes them in and says so itself. */
  async function takeRecipe(tables: string | null): Promise<readonly string[] | null> {
    if (tables === null) return null;
    if (text === null) {
      recipe = tables;
      await read();
      return null;
    }
    const refused = await attempt(() => ({ op: "decode", recipe: tables }));
    if (refused) state.textContent = unwritten(refused.why);
    return refused?.why ?? null;
  }

  /** Applies `edit`, as `attempt` does: null, else why it can't be made, as lines. */
  async function change(edit: () => Edit | null): Promise<string[] | null> {
    if (!(await read())) return [state.textContent];
    const refused = await take(attempt(edit));
    if (!refused) return null;
    return refused.checked ? ["The sidecar wouldn't check with that change:", ...refused.why] : [`That change can't be made: ${refused.why.join("; ")}`];
  }

  type Refused = { checked: boolean; why: readonly string[] };

  /** Applies the edit `edit` gives, once those before it are made or refused, to the file they
   * left; it gives null where they left it nothing to do. The file is kept only if the sidecar
   * then checks: null, else why not, as the edit refused it, or as the check refused the file it
   * made (`checked`). */
  function attempt(edit: () => Edit | null): Promise<Refused | null> {
    const made = edits.then(() => {
      const e = edit();
      return e && text !== null ? make(text, e) : null;
    });
    edits = made.catch(() => undefined);
    return made;
  }

  async function make(from: string, edit: Edit): Promise<Refused | null> {
    let next: { text: string; hand: HandAnnotation[] };
    let list: Annotation[];
    let tables: readonly Analysis[];
    try {
      next = await worker.run(from, edit);
    } catch (e) {
      return { checked: false, why: [message(e)] };
    }
    try {
      const whole = await readSidecar(sidecar.src, next.text, sidecar.annotations);
      [list, tables] = [whole.annotations, whole.analyses ?? []];
    } catch (e) {
      return { checked: true, why: message(e).split("\n").filter(Boolean) };
    }
    text = next.text;
    hand = next.hand;
    done = null;
    resolved = list;
    decodeTables = tables;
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
      const pick = Object.assign(document.createElement("button"), { type: "button", className: "pick" });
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
      pick.addEventListener("click", () => writing.read(a.id));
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
            const why = await change(() => {
              const from = placeOf(a.id);
              return from < 0 || hand[from + by] === undefined ? null : { op: "move", from, to: from + by };
            });
            if (why) say(problem, why[0], why.slice(1));
            else list.querySelectorAll<HTMLButtonElement>(".move")[2 * placeOf(a.id) + (by < 0 ? 0 : 1)]?.focus();
          });
          li.append(b);
        }
      }
      return li;
    });
    list.replaceChildren(...items);
  }

  /** The place of note `id` in the file, once the changes before are made. */
  const placeOf = (id: string) => hand.findIndex((h) => h.id === id);

  /** `n` as the file has it: times as text, less the move that it is drawn with. */
  function fields(n: WrittenNote): Fields {
    const out: Fields = { id: n.id };
    if (n.ref === null) {
      const d = moved(n.channels);
      out.start = timeText(n.start - d, tb);
      if (n.end !== null) out.end = timeText(n.end - d, tb);
      if (n.channels.length > 0) out.channels = [...n.channels];
    } else out.ref = n.ref;
    for (const k of ["label", "kind", "text", "paint"] as const) if (n[k]) out[k] = n[k];
    if (n.measure) out.measure = n.measure;
    return out;
  }

  /** What the reader made of note `was`, as an edit of it: the fields to set, and those to take
   * out. The rest stay as the file has them. */
  function changes(was: WrittenNote, note: WrittenNote): { fields: Partial<Fields>; remove: string[] } {
    const [a, b] = [fields(was), fields(note)];
    const changed = (["id", "start", "end", "channels", "label", "kind", "text", "paint", "measure", "ref"] as const).filter((k) => JSON.stringify(a[k]) !== JSON.stringify(b[k]));
    return { fields: Object.fromEntries(changed.map((k) => [k, b[k]])), remove: changed.filter((k) => b[k] === undefined) };
  }

  const writing = view[WRITING]({
    measure: (id) => hand[placeOf(id)]?.measure ?? null,
    put: (note, was) =>
      change(() => {
        if (!was) return { op: "insert", index: hand.length, fields: fields(note) };
        const index = placeOf(was.id);
        return index < 0 ? null : { op: "change", index, ...changes(was, note) };
      }),
    remove: (id) => change(() => (placeOf(id) < 0 ? null : { op: "remove", index: placeOf(id) })),
  });

  on(byId("note-new"), "click", () => writing.write());
  on(view, "tickwave-recipe" as keyof HTMLElementEventMap, ((e: CustomEvent<{ recipe: string | null }>) => {
    void take(takeRecipe(e.detail.recipe));
  }) as (e: Event) => void);
  /** Saves the file: back where `tickwave open` serves it, else as a download. */
  async function save(): Promise<void> {
    await read();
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
    if (opening && !(await read())) return;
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
  if (sidecar.written) void read();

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
      await read();
      await settled();
      readHolds = holds();
      return text;
    },
    async decode(tables) {
      if (!(await read())) return;
      const refused = await take(attempt(() => ({ op: "decode", tables })));
      if (refused) state.textContent = unwritten(refused.why);
    },
    shaped() {
      if (text !== null) renderList();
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
      others?.close(false);
      view[WRITING](null);
      worker.end();
      panel.hidden = true;
      state.textContent = "";
    },
  };
}
