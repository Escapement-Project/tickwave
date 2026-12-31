// The Open page's side of the notes: a reader writes them on the view's card (the view's
// writing.ts), and this keeps them in the hand-written file of the recording's sidecar, edited in
// place through the Rust core (convert-wasm's editAnnotations), which keeps the file's comments,
// order and layout: the file beside the recording, or the one the recording bundles. A change is
// kept only once the sidecar checks, as `tickwave annotations check` checks it, so the text in
// hand always does. A reader's change of the view's decoders goes into the file's `[[decode]]`
// tables the same way, and which analog channels they have share a row into its `[[overlay]]` tables.
// The persistence views they set up go in as it is saved. The page's Save control saves the file: back
// where `tickwave open` serves it, or as a download.

import { bundledSidecar, readSidecar, type Annotation, type RecordingInfo, type Sidecar as Read, type TickwaveView } from "tickwave";
import { isAgents, type Analysis, type DeclaredOverlay, type DeclaredPersistence } from "../web/src/annotations.ts";
import type { Edit, Fields, FromWorker, HandAnnotation, ToWorker, ViewTable } from "../web/src/convert/protocol.ts";
import type { Expected } from "../web/src/decode/protocol.ts";
import { join, split } from "../web/src/one-row.ts";
import { expectedAs } from "../web/src/expected.ts";
import { fileNameOf } from "../web/src/names.ts";
import { Names } from "../web/src/render/names.ts";
import { formatInterval } from "../web/src/readouts.ts";
import type { Role } from "../web/src/roles.ts";
import { readingStep } from "../web/src/source.ts";
import { startWorker, type StartedWorker } from "../web/src/wasm/start.ts";
import { tr } from "../web/src/tr.ts";
import { CHANGING } from "../web/src/elements/changing.ts";
import { download as offer } from "../web/src/elements/dom.ts";
import { WRITING, type WrittenNote } from "../web/src/elements/writing.ts";
import type { Note, Opening } from "./carry.ts";
import { shared, type FileStand } from "./changes.ts";
import { timeText } from "./editor-fields.ts";
import { LaidViews } from "./laid.ts";
import type { Said } from "./steps.ts";
import { naming } from "./alone.ts";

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
  /** While the view shapes: the ticks a note on `channels` that measures `measure` is drawn moved by. It
   * is written where it is drawn, and the file holds it unmoved. */
  movedBy?: (channels: readonly string[], measure?: string) => number;
  /** The notes go into the recording Save writes, not into a file of their own. */
  held?: boolean;
  /** Save writes the recording with every file of the sidecar in it, not the hand-written one alone:
   * what an agent wrote can go from its own. */
  whole?: boolean;
  /** `file` was written here and is saved nowhere: the editor reads it at once. */
  written?: boolean;
  /** For a sidecar that is in the recording alone: the files that its hand-written one, of this text,
   * includes, which go with it when it goes into a file. */
  inside?: (text: string) => Promise<readonly File[]>;
  /** What the reader had made of the file before, and the agents' notes they had taken out: the
   * editor has that at once. */
  again?: { readonly text: string; readonly gone: readonly string[] };
}

/** Hears of a change once it's in the file, which `was` one thing and `is` another now, `says` what it
 * was where that is known. */
export type Made = (was: FileStand, is: FileStand, says?: Said) => void;

/** What the editor has to say, where the page's Save is. */
export interface EditorTells {
  /** The reader asks for a change of the file. */
  asked(): Made;
  /** The persistence views are others, or may be. */
  laid(): void;
  /** The file's text went from `was` to `is`, as Save has it, by no change of theirs. */
  rewritten(was: string, is: string): void;
  /** What there is to save has changed, or been saved. */
  changed(): void;
  /** What a save did: a word, and the whole of it. */
  done(says: string, whole: string): void;
  /** Why something couldn't be done, and a line for each part of it. */
  refused(lead: string, items?: readonly string[]): void;
  /** The file has been read that couldn't be: what `refused` said of it holds no more. */
  reads(): void;
}

/** How a recording is to open in place of how its sidecar has it, and what Save says of that. */
export interface Opens {
  readonly view: Opening;
  readonly said: string;
}

export interface Editor {
  /** What has changes not yet saved or downloaded, null for nothing: a note being written is one, and
   * any change on its way into the file; with `held`, any note is. */
  readonly unsaved: "annotations" | "persistence views" | null;
  /** Whether a note is being written that isn't in the file. */
  readonly writing: boolean;
  /** Whether the file holds something that isn't saved: what `save` would write. */
  readonly differs: boolean;
  /** What it holds that the file as it came doesn't, by what a reader calls that; null for nothing. */
  readonly added: "notes" | "decoders" | "expected errors" | "joined rows" | "persistence views" | null;
  /** Whether it is another file than came: `added`, or saved to have the recording open otherwise. */
  readonly altered: boolean;
  /** The file as it was last saved, and the agents' notes gone by then, where that is another than
   * came: what is opened again from where it came hasn't got it. */
  readonly kept: { readonly text: string; readonly gone: readonly string[] } | null;
  /** The hand-written file as edited; null until the editor has read it. */
  readonly text: string | null;
  /** The hand-written file's notes, each with its ticks as the file holds them. */
  notes(): Note[];
  /** The file's `[[decode]]` tables, which take the view's decoders as the reader changes them. */
  tables(): readonly Analysis[];
  /** The roles that its sidecar declares. */
  roles(): readonly Role[];
  /** The errors the file says are expected, as its `[view]` table has them. */
  readonly expected: Pick<ViewTable, "expected" | "expected_kinds">;
  /** The file's overlays: which channels share a row. */
  overlays(): readonly DeclaredOverlay[];
  /** The file's persistence views, which it has as the reader set them up once `settled`. */
  laid(): readonly DeclaredPersistence[];
  /** The persistence views as the reader has them, in the file or not. */
  readonly views: Pick<LaidViews, "has" | "kept" | "putBack">;
  /** Whether it holds anything: a note, a decoder, channels in one row, a persistence view or an error
   * expected. */
  readonly holds: boolean;
  /** The agents' notes, by id: those that the reader took out, and those that are left. */
  readonly agents: { readonly gone: readonly string[]; readonly left: readonly string[] };
  /** Puts `tables` in place of the file's decoders, which the view then runs. */
  decode(tables: readonly Analysis[]): Promise<void>;
  /** The file's notes, and its notes and `[[decode]]` tables as last saved, none of either where it
   * never was; null until the editor has read it. */
  readonly standing: { readonly notes: readonly HandAnnotation[]; readonly saved: { readonly notes: readonly HandAnnotation[]; readonly tables: readonly Analysis[] } } | null;
  /** The view's shape changed: the list shows the notes where they are now drawn. */
  shaped(): void;
  /** The file's name. */
  readonly name: string;
  /** The page saved `text`, the file as `read` gave it, as `written` in the recording it names
   * `recording`, which with `opens` then opens so. */
  bundled(text: string, written: string, recording: string, opens: Opens | null): void;
  /** Resolves once every change the reader has made, of the notes, of the view's decoders or of the
   * persistence views, is in the file or refused, and a file being read is read. The first waits for
   * the worker that edits it. */
  settled(): Promise<void>;
  /** Saves the hand-written file: back where `tickwave open` serves it, else as a download. With
   * `opens`, the recording opens so from then on. */
  save(opens: Opens | null): Promise<void>;
  /** Downloads the hand-written file alone, with `opens` as `save` has it. */
  download(opens: Opens | null): Promise<void>;
  /** Puts the file back as it was last saved. */
  discard(): Promise<void>;
  /** Runs `what` once every change asked for is in the file or refused, and before any asked for later.
   * It counts as one on its way itself. */
  inTurn(what: () => Promise<void>): Promise<void>;
  /** For `inTurn`: the file's text becomes what `turn` makes of it, and the agents' notes `out` are out;
   * null for as it is. Throws, with all as it was, where the sidecar then can't be read. */
  putBack(turn: ((text: string) => string) | null, out: readonly string[] | null): Promise<void>;
  /** The hand-written file's text once `settled`, reading it first where the editor hasn't; null
   * where it can't. */
  read(): Promise<string | null>;
  /** Puts the editor away for another recording. */
  close(): void;
}

const byId = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

/** A hand-written file's text, its notes and its `[view]` table. */
type Edited = Omit<Extract<FromWorker, { op: "edited" }>, "op">;

/** `view` whole, the errors it says are expected in an order of their own. */
const wholeView = (view: ViewTable) => ({ channels: view.channels ?? [], start: view.start, end: view.end, expected: [...(view.expected ?? [])].sort(), expected_kinds: [...(view.expected_kinds ?? [])].sort() });

/** The worker that edits: the converter's, kept for edits only. One request at a time. */
class EditWorker {
  #worker: StartedWorker | null = null;
  #queue: Promise<unknown> = Promise.resolve();

  run(text: string, edit: Edit | null): Promise<Edited> {
    const next = this.#queue.then(
      () =>
        new Promise<Edited>((resolve, reject) => {
          this.#worker ??= startWorker("tickwave-convert-worker.js", "tickwave editor");
          const w = this.#worker;
          w.onmessage = (e: MessageEvent<FromWorker>) => {
            const m = e.data;
            if (m.op === "edited") resolve(m);
            else if (m.op === "failed") reject(new Error(m.message));
          };
          w.onerror = (e) => {
            e.preventDefault();
            this.#worker?.terminate();
            this.#worker = null;
            reject(new Error(e.message || tr("the editor's worker failed to start")));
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

/** `text`, a sidecar's hand-written file, or "" for a new one, with `edits` made one after another. */
export async function edited(text: string, ...edits: readonly Edit[]): Promise<string> {
  const worker = new EditWorker();
  try {
    for (const edit of edits) ({ text } = await worker.run(text, edit));
    return text;
  } finally {
    worker.end();
  }
}

/** `text`, a sidecar's hand-written file, without the channels `gone` among those its recording opens
 * with; as it is where it can't be read, which whatever takes it next says. */
export async function opensWithout(text: string, gone: readonly string[]): Promise<string> {
  if (gone.length === 0 || text === "") return text;
  const worker = new EditWorker();
  try {
    const { view } = await worker.run(text, null);
    const channels = view.channels?.filter((c) => !gone.includes(c));
    if (channels?.length === view.channels?.length) return text;
    return (await worker.run(text, { op: "view", channels, start: view.start, end: view.end })).text;
  } catch {
    return text;
  } finally {
    worker.end();
  }
}

/** The edit that has a file declare `role`. */
export function declaring({ name, label, colour, weight, dash }: Role): Edit {
  return { op: "role", fields: { name, ...(label !== name && { label }), ...(colour && { colour: [colour.day, colour.night] }), ...(weight !== 0 && { weight }), ...(dash && { dash }) } };
}

/** The editor for the recording `info` shown in `view`. */
export function attachEditor(view: TickwaveView, info: RecordingInfo, sidecar: Sidecar, tell: EditorTells): Editor {
  const list = byId("notes");
  const tb = info.timebase;
  const worker = new EditWorker();
  const abort = new AbortController();
  const on = <K extends keyof HTMLElementEventMap>(el: EventTarget, type: K, f: (e: HTMLElementEventMap[K]) => void) =>
    el.addEventListener(type, f as EventListener, { signal: abort.signal });

  /** The hand-written file as edited, and as last saved, downloaded or read. */
  let text: string | null = null;
  let saved: string | null = null;
  /** What a file holds that this edits: its notes, its decoders, and how the recording opens with
   * which errors expected; and the agents' notes that are out of the files beside it. */
  const nothing = { notes: [] as readonly HandAnnotation[], tables: [] as readonly Analysis[], overlays: [] as readonly DeclaredOverlay[], laid: [] as readonly DeclaredPersistence[], opens: wholeView({}), gone: [] as readonly string[] };
  let savedHolds = nothing;
  /** The file as it came, and what it held. */
  let came = { text: null as string | null, ...nothing };
  /** What the text `read` last gave holds, which the reader can have changed by the time it's saved. */
  let readHolds = nothing;
  const holds = () => ({ notes: hand, tables: decodeTables, overlays, laid, opens, gone });
  let etag: string | null = null;
  let hand: HandAnnotation[] = [];
  let resolved: Annotation[] = [];
  /** The file's `[[decode]]` tables, as it was last read. */
  let decodeTables: readonly Analysis[] = [];
  let roles: readonly Role[] = [];
  let { opens, gone, laid, overlays } = nothing;
  /** The file in hand is `next`, which reads as `whole`. */
  function has(next: Edited, whole: Read): void {
    [text, hand, opens, resolved, decodeTables] = [next.text, next.hand, wholeView(next.view), whole.annotations, whole.analyses ?? []];
    [overlays, laid, roles] = [whole.overlays, whole.persistences, whole.roles];
  }
  /** Reads the text `from`, and holds what that says. */
  async function takes(from: string): Promise<void> {
    const next = await worker.run(from, null);
    has(next, await readSidecar(sidecar.src, next.text, sidecar.annotations));
  }
  const views = new LaidViews(view, { unsaved: () => tell.changed(), others: () => tell.laid() });
  /** What it holds, for one to say what a change of it was. */
  const stand = (): FileStand => ({ text: text ?? "", notes: hand, tables: decodeTables, opens, gone: gone.map((id) => ({ id, label: resolved.find((a) => a.id === id)?.label ?? undefined })) });
  let starting: Promise<boolean> | null = null;
  /** The view's decoders as a reader changed them while the sidecar was read: written in before
   * the view is handed the file, so the view never sees the tables it no longer has. */
  let recipe: { readonly tables: string; readonly made: Made } | null = null;
  /** The reader's changes on their way into the file, and what runs `inTurn` after those. */
  const [taking, turning] = [new Set<Promise<unknown>>(), new Set<Promise<unknown>>()];
  function take<T>(change: Promise<T>, among = taking): Promise<T> {
    const taken = change.finally(() => among.delete(taken));
    among.add(taken);
    return taken;
  }
  /** The changes on their way, in the file or refused, and the file read where that is under way. */
  const arrived = async () => {
    // A change of the view's decoders comes here once the view has made it.
    await view[CHANGING]();
    await starting;
    await Promise.all(taking);
  };
  const settled = async () => {
    await arrived();
    await Promise.all(turning);
    if (views.unsaved && (await read())) await layIn();
  };
  /** Settles once the last edit asked for is made or refused. */
  let edits: Promise<unknown> = Promise.resolve();

  const at = sidecar.save ?? sidecar.annotations;
  const ownName = sidecar.file?.name ?? ((at && fileNameOf(new URL(at, location.href))) || `${sidecar.recording.replace(/\.tickwave$/i, "")}.annotations.toml`);
  const message = (e: unknown) => (e instanceof Error ? e.message : String(e));
  /** Where the file's tables can't take the view's, as in a file whose `decode` is an inline
   * array, and why, in the edit's or the check's words: the change stays in the view. */
  const unwritten = (why: readonly string[]) => tell.refused(tr("The decoders' change can't go into the sidecar: {why}", { why: why.join("; ") }));
  const blank = () => hand.length + decodeTables.length + overlays.length + laid.length === 0 && opens.expected.length + opens.expected_kinds.length === 0;
  // A new file that holds nothing is nothing to save.
  const written = () => text !== null && (sidecar.held ? !blank() : gone.join("\n") !== savedHolds.gone.join("\n") || (text !== saved && !(saved === null && blank())));
  const differs = () => views.unsaved || written();
  const landing = () => taking.size + turning.size > 0 || view[CHANGING]() !== null;
  const unsaved = () => (writing.unfinished || landing() || written() ? "annotations" : views.unsaved ? "persistence views" : null);
  const warnOnLeave = (e: BeforeUnloadEvent) => {
    if (unsaved()) e.preventDefault();
  };
  /** The ticks a note is drawn moved by. */
  const moved = (n: Pick<WrittenNote, "channels" | "measure"> | Annotation) => sidecar.movedBy?.(n.channels ?? [], n.measure?.channel) ?? 0;
  on(window, "beforeunload" as keyof HTMLElementEventMap, warnOnLeave as (e: Event) => void);

  /** Why the file couldn't be read, once that was tried. */
  let unread = "";
  /** An empty file for the recording. */
  async function begun(): Promise<string> {
    if (!info.contentId) throw new Error(tr("the recording states no content id for a sidecar to pin"));
    return (await worker.run("", { op: "start", recording: sidecar.recording, recording_id: info.contentId })).text;
  }

  /** Reads the file to edit, or starts one. */
  async function start(): Promise<boolean> {
    try {
      let from: string | null = null;
      if (sidecar.save && sidecar.annotations) {
        const r = await fetch(sidecar.save, { cache: "no-store" });
        if (!r.ok) throw new Error(tr("{file} didn't arrive: the server answered {status}", { file: ownName, status: r.status }));
        etag = r.headers.get("ETag");
        from = await r.text();
      } else if (sidecar.annotations) {
        const r = await fetch(sidecar.annotations);
        if (!r.ok) throw new Error(tr("{file} didn't arrive: the server answered {status}", { file: ownName, status: r.status }));
        from = await r.text();
      } else if (sidecar.file) from = await sidecar.file.text();
      // A recording that carries its sidecar: its hand-written file, whose includes it carries too.
      const bundled = from === null && info.bundled === true ? await bundledSidecar(sidecar.src) : null;
      if (bundled) from = bundled.text;
      await takes(from ?? (await begun()));
      // A new file is a change until it is saved; one read from its place or the bundle is not.
      saved = (sidecar.annotations || sidecar.file || bundled) && !sidecar.written ? text : null;
      savedHolds = saved === null ? nothing : holds();
      came = { text: saved, ...savedHolds };
      const { again } = sidecar;
      if (again) {
        await takes(again.text);
        // One saved without them has none to take out.
        without(again.gone.filter((id) => resolved.some((a) => a.id === id)));
      }
    } catch (e) {
      unread = tr("The sidecar can't be edited here: {why}", { why: message(e) });
      tell.refused(unread);
      starting = null;
      return false;
    }
    if (unread) tell.reads();
    unread = "";
    const waited = recipe;
    recipe = null;
    const unwrittenWhy = waited && (await takeRecipe(waited.tables, waited.made));
    view.annotationsText = text;
    renderList();
    tell.changed();
    if (unwrittenWhy) unwritten(unwrittenWhy);
    return true;
  }

  /** Whether the file is read, reading it first where it isn't. */
  const read = () => (text !== null ? Promise.resolve(true) : (starting ??= start()));

  /** The view's decoders as a reader changed them, into the file's `[[decode]]` tables: null where
   * they went in, else why not, which the page says. Where the file isn't
   * read yet, reading it writes them in and says so itself. */
  async function takeRecipe(tables: string, made: Made): Promise<readonly string[] | null> {
    if (text === null) {
      recipe = { tables, made };
      await read();
      return null;
    }
    const refused = await attempt(() => ({ op: "decode", recipe: tables }), made);
    if (refused) unwritten(refused.why);
    return refused?.why ?? null;
  }

  /** Applies `edit`, as `attempt` does: null, else why it can't be made, as lines. */
  function change(edit: () => Edit | readonly Edit[] | null): Promise<string[] | null> {
    const made = tell.asked();
    const making = async () => {
      if (!(await read())) return [unread];
      const refused = await attempt(edit, made);
      if (!refused) return null;
      return refused.checked ? [tr("The sidecar wouldn't check with that change:"), ...refused.why] : [tr("That change can't be made: {why}", { why: refused.why.join("; ") })];
    };
    return take(making());
  }

  type Refused = { checked: boolean; why: readonly string[] };

  /** Applies the edit `edit` gives, or several as one, once those before it are made or refused, to
   * the file they left; it gives null where they left it nothing to do. The file is kept only if the
   * sidecar then checks: null, else why not, as the edit refused it, or as the check refused the file
   * it made (`checked`). `made` hears of it. */
  const attempt = (edit: () => Edit | readonly Edit[] | null, made: Made) =>
    after<Refused | null>(() => {
      const e = edit();
      return e && text !== null ? make(text, [e].flat(), made) : null;
    });

  /** `what`, once the edits before it are made or refused. */
  function after<T>(what: () => Promise<T> | T): Promise<T> {
    const made = edits.then(what);
    edits = made.catch(() => undefined);
    return made;
  }

  /** The file becomes `from`, its text, with `all` made in it. */
  async function make(from: string, all: readonly Edit[], made: Made): Promise<Refused | null> {
    let next: Edited;
    let whole: Read;
    try {
      next = await worker.run(from, all[0] ?? null);
      for (const edit of all.slice(1)) next = await worker.run(next.text, edit);
    } catch (e) {
      return { checked: false, why: [message(e)] };
    }
    try {
      whole = await readSidecar(sidecar.src, next.text, sidecar.annotations);
    } catch (e) {
      return { checked: true, why: message(e).split("\n").filter(Boolean) };
    }
    const was = stand();
    has(next, whole);
    // The view has them so itself. A file only read, it hasn't, and takes them from the text it's given.
    views.saved(laid);
    // Changed back, the file is what was saved, which an edit there and back needn't give.
    if (saved !== null && JSON.stringify(holds()) === JSON.stringify(savedHolds)) text = saved;
    view.annotationsText = text;
    renderList();
    made(was, stand());
    tell.changed();
    return null;
  }

  async function putBack(turn: ((text: string) => string) | null, out: readonly string[] | null): Promise<void> {
    if (turn) {
      await takes(turn(text!));
      views.saved(laid);
      view.annotationsText = text;
    }
    if (out) without(out);
    renderList();
    tell.changed();
  }

  const inTurn = (what: () => Promise<void>) => take(arrived().then(() => after(what)), turning);

  /** The persistence views as the reader has them, into the file. Where it can't take them, the page
   * says why, and they stay in the view. */
  async function layIn(): Promise<void> {
    const lay = attempt(() => {
      const tables = views.tables(text!, tb);
      return tables && { op: "persistence", tables };
    }, (was, is) => tell.rewritten(was.text, is.text));
    const why = await lay.then((refused) => refused?.why ?? null, (e: unknown) => [message(e)]);
    if (why) tell.refused(tr("The persistence views can't go into the sidecar: {why}", { why: why.join("; ") }));
  }

  /** Each annotation, in sidecar order: the hand-written file's, then each generator's. */
  function renderList(): void {
    const handIds = hand.map((h) => h.id);
    // The first that names it.
    const naming = new Map(resolved.toReversed().map((a) => [a.ref, a.id]));
    const items = resolved.filter((a) => !gone.includes(a.id)).map((a) => {
      const li = document.createElement("li");
      const index = a.source === null ? handIds.indexOf(a.id) : -1;
      const pick = Object.assign(document.createElement("button"), { type: "button", className: "pick" });
      const d = moved(a);
      const at = (tick: number) => formatInterval(tick + d, tb, readingStep(info));
      const when = a.end === null ? at(a.start) : tr("{first} to {second}", { first: at(a.start), second: at(a.end) });
      pick.append(
        Object.assign(document.createElement("span"), { className: "what", textContent: [a.id, a.kind, a.label].filter(Boolean).join(" · ") }),
        Object.assign(document.createElement("span"), { className: "when", textContent: when }),
      );
      const named = a.source === null ? undefined : naming.get(a.id);
      const from = a.source === null ? (a.ref ? tr("names {name}", { name: a.ref }) : null) : named === undefined ? tr("from {from}", { from: a.source }) : tr("from {name}, named {id}", { name: a.source, id: named });
      if (from) pick.append(Object.assign(document.createElement("span"), { className: "from", textContent: from }));
      pick.addEventListener("click", () => writing.read(a.id));
      li.append(pick);
      if (index >= 0) {
        for (const [glyph, by, label] of [
          ["↑", -1, tr("Move up: {name}", { name: a.id })],
          ["↓", 1, tr("Move down: {name}", { name: a.id })],
        ] as const) {
          const b = Object.assign(document.createElement("button"), { type: "button", className: "move", textContent: glyph });
          b.setAttribute("aria-label", label);
          b.disabled = index + by < 0 || index + by >= hand.length;
          b.addEventListener("click", async () => {
            const why = await change(() => {
              const from = placeOf(a.id);
              return from < 0 || hand[from + by] === undefined ? null : { op: "move", from, to: from + by };
            });
            if (why) tell.refused(why[0], why.slice(1));
            else list.querySelectorAll<HTMLButtonElement>(".move")[2 * placeOf(a.id) + (by < 0 ? 0 : 1)]?.focus();
          });
          li.append(b);
        }
      }
      return li;
    });
    // One by one: a call takes only so many.
    const all = new DocumentFragment();
    for (const li of items) all.append(li);
    list.replaceChildren(all);
  }

  /** Takes agent's note `id` out, once the changes before are made: null, else why it stays. */
  async function takeOut(id: string, made: Made): Promise<string[] | null> {
    if (!(await read())) return [unread];
    return after<string[] | null>(() => {
      const mine = hand.find((h) => h.ref === id);
      if (mine) return [tr("Your note {name} is about this one. Remove yours first.", { name: mine.id })];
      if (laid.some(({ span }) => span?.by === "annotation" && span.id === id)) return [tr("A persistence view lies over it, in the sidecar.")];
      const was = stand();
      without([...gone, id]);
      renderList();
      made(was, stand());
      tell.changed();
      return null;
    });
  }

  /** The agents' notes `ids` are out, and no others. */
  function without(ids: readonly string[]): void {
    gone = ids;
    writing.without(ids);
  }

  /** The errors `all` into the file as those the reader expects, the rest of how it opens as it is:
   * whether it took them, which the page says where it didn't. */
  async function expecting(all: Expected, made: Made): Promise<boolean> {
    if (!(await read())) return false;
    const refused = await attempt(() => ({ op: "view", start: opens.start, end: opens.end, ...expectedAs(all) }), made);
    if (refused) tell.refused(tr("Which errors you expect can't go into the sidecar: {why}", { why: refused.why.join("; ") }));
    return refused === null;
  }

  /** Channel `from` into the row of `onto`, or out of the one it shares, in the file's `[[overlay]]`
   * tables. Where it can't take that, the page says why. */
  async function share(from: string, onto: string | null, made: Made): Promise<void> {
    if (!(await read())) return;
    const names = new Names(info);
    const shown = (name: string) => names.of(name).shown;
    const refused = await attempt(() => {
      const units = new Map(info.channels.flatMap((c) => (c.kind === "analog" && c.unit !== "" ? [[c.name, c.unit]] : [])));
      const rows = { overlays, unit: (c: string) => units.get(c) ?? null };
      const made = onto === null ? [split(rows, from)] : join(rows, from, onto);
      const all = made.flatMap((e) => (e ? [{ op: "overlay", ...e } as const] : []));
      return all.length > 0 ? all : null;
    }, (was, is) => made(was, is, shared(shown(from), onto === null ? null : shown(onto))));
    if (refused) tell.refused(tr("Which channels share a row can't go into the sidecar: {why}", { why: refused.why.join("; ") }));
  }

  /** The place of note `id` in the file, once the changes before are made. */
  const placeOf = (id: string) => hand.findIndex((h) => h.id === id);

  /** `n` as the file has it: times as text, less the move that it is drawn with. */
  function fields(n: WrittenNote): Fields {
    const out: Fields = { id: n.id };
    if (n.ref === null) {
      const d = moved(n);
      out.start = timeText(n.start - d, tb);
      if (n.end !== null) out.end = timeText(n.end - d, tb);
      if (n.channels.length > 0) out.channels = [...n.channels];
    } else out.ref = n.ref;
    for (const k of ["label", "kind", "text", "paint"] as const) if (n[k]) out[k] = n[k];
    if (n.measure) out.measure = n.measure;
    if (Object.keys(n.values).length > 0) out.values = n.values;
    return out;
  }

  /** What the reader made of note `was`, as an edit of it: the fields to set, and those to take
   * out. The rest stay as the file has them. */
  function changes(was: WrittenNote, note: WrittenNote): { fields: Partial<Fields>; remove: string[] } {
    const [a, b] = [fields(was), fields(note)];
    const changed = (["id", "start", "end", "channels", "label", "kind", "text", "paint", "measure", "values", "ref"] as const).filter((k) => JSON.stringify(a[k]) !== JSON.stringify(b[k]));
    return { fields: Object.fromEntries(changed.map((k) => [k, b[k]])), remove: changed.filter((k) => b[k] === undefined) };
  }

  const writing = view[WRITING]({
    measure: (id) => hand[placeOf(id)]?.measure ?? null,
    put: (note, was) =>
      change(() => {
        const index = was ? placeOf(was.id) : -1;
        // One that is gone by now, as Undo took it back, is written anew.
        const written: Edit = was && index >= 0 ? { op: "change", index, ...changes(was, note) } : { op: "insert", index: hand.length, fields: fields(note) };
        return note.role ? [declaring(note.role), written] : written;
      }),
    removes: (id) => sidecar.whole === true && isAgents(id.split("/")[0]),
    // No id that a person gives has a "/".
    remove: (id) => (id.includes("/") ? take(takeOut(id, tell.asked())) : change(() => (placeOf(id) < 0 ? null : { op: "remove", index: placeOf(id) }))),
    expects: (all) => take(expecting(all, tell.asked())),
    added: (id) => placeOf(id) >= 0 && !savedHolds.notes.some((n) => n.id === id),
    share: sidecar.held ? null : (from, onto) => take(share(from, onto, tell.asked())),
  });

  on(view, "tickwave-recipe" as keyof HTMLElementEventMap, (({ detail: { recipe } }: CustomEvent<{ recipe: string | null }>) => {
    if (recipe !== null) void take(takeRecipe(recipe, tell.asked()));
  }) as (e: Event) => void);
  /** The file to write: as it is `from` now, and with the recording opening `so`, `body`. Null
   * where there is none, or the file can't take that, which the page then says. */
  async function writes(so: Opens | null): Promise<{ from: string; body: string; holds: typeof nothing } | null> {
    await read();
    await settled();
    if (text === null) return null;
    const now = { from: text, holds: holds() };
    const own = sidecar.inside ? naming(text, sidecar.recording) : text;
    try {
      return { ...now, body: so ? (await worker.run(own, { op: "view", ...so.view })).text : own };
    } catch (e) {
      tell.refused(tr("{file} wasn't saved: {why}", { file: ownName, why: message(e) }));
      return null;
    }
  }

  /** `body` is saved, of the file as it was `from`: the file in hand from now on, but where the reader
   * has changed that since. The recording opens `so` from then on. Says `whole` of it. */
  function kept(from: string, body: string, held: typeof nothing, whole: string, so: Opens | null): void {
    [saved, savedHolds] = [body, so ? { ...held, opens: wholeView({ ...held.opens, start: undefined, end: undefined, ...so.view }) } : held];
    if (text === from && body !== from) {
      view.annotationsText = text = body;
      opens = savedHolds.opens;
      tell.rewritten(from, body);
    }
    tell.changed();
    if (!differs()) tell.done(tr("Saved"), [whole, so?.said].filter(Boolean).join(". "));
  }

  async function download(so: Opens | null): Promise<void> {
    const w = await writes(so);
    if (!w) return;
    const beside = (await sidecar.inside?.(w.body)) ?? [];
    offer(ownName, new Blob([w.body], { type: "application/toml" }));
    for (const f of beside) offer(f.name, f);
    // Where it has a place beside the recording, a copy elsewhere leaves that as it was. What went
    // from an agent's file isn't in this one.
    if (!sidecar.save && !sidecar.held) kept(w.from, w.body, { ...w.holds, gone: savedHolds.gone }, tr("Downloaded {file}", { file: [ownName, ...beside.map((f) => f.name)].join(", ") }), so);
  }

  /** One at a time: each goes over the version that the one before it wrote. */
  let saves = Promise.resolve();
  const save = (so: Opens | null) => (saves = saves.then(() => saveNow(so)));

  async function saveNow(so: Opens | null): Promise<void> {
    if (!sidecar.save) return download(so);
    const w = await writes(so);
    if (!w) return;
    let r: Response;
    try {
      r = await fetch(sidecar.save, {
        method: "PUT",
        headers: { "Content-Type": "application/toml", ...(etag ? { "If-Match": etag } : { "If-None-Match": "*" }) },
        body: w.body,
      });
    } catch (e) {
      tell.refused(tr("{file} wasn't saved: the server gave no answer, so tickwave open may have stopped ({why}).", { file: ownName, why: message(e) }));
      return;
    }
    if (r.ok) {
      etag = r.headers.get("ETag");
      kept(w.from, w.body, w.holds, tr("Saved {file}", { file: ownName }), so);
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
    if (r.status === 412) tell.refused(tr("{file} changed on disk since this page read it, so it wasn't saved over. Download your version to compare, or reload the page to edit the one on disk.", { file: ownName }));
    else if (r.status === 400) tell.refused(tr("{file} wasn't saved: it doesn't check.", { file: ownName }), why.split("\n").filter(Boolean));
    else {
      const given = { file: ownName, status: r.status };
      tell.refused(why ? tr("{file} wasn't saved: the server answered {status}: {why}.", { ...given, why }) : tr("{file} wasn't saved: the server answered {status}.", given));
    }
  }

  /** The file as last saved, or an empty one, and with it the decoders and persistence views that
   * the view has. */
  async function discard(made: Made): Promise<void> {
    if (text === null) return views.discard();
    const was = stand();
    const to = saved ?? (await begun());
    await putBack(() => to, savedHolds.gone);
    views.discard();
    made(was, stand());
  }

  list.replaceChildren();
  if (sidecar.written || sidecar.again) void read();

  return {
    get unsaved() {
      return unsaved();
    },
    get writing() {
      return writing.unfinished;
    },
    get differs() {
      return differs();
    },
    get added() {
      if (text === null) return views.unsaved ? "persistence views" : null;
      if (gone.length > 0 || JSON.stringify(hand) !== JSON.stringify(came.notes)) return "notes";
      if (JSON.stringify(decodeTables) !== JSON.stringify(came.tables)) return "decoders";
      if (JSON.stringify([opens.expected, opens.expected_kinds]) !== JSON.stringify([came.opens.expected, came.opens.expected_kinds])) return "expected errors";
      if (JSON.stringify(overlays) !== JSON.stringify(came.overlays)) return "joined rows";
      return views.unsaved || JSON.stringify(laid) !== JSON.stringify(came.laid) ? "persistence views" : null;
    },
    get altered() {
      return views.unsaved || (text !== null && (gone.length > 0 || (text !== came.text && !(saved === null && blank()))));
    },
    get kept() {
      return saved === null || (saved === came.text && savedHolds.gone.length === 0) ? null : { text: saved, gone: savedHolds.gone };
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
    bundled(from, written, recording, so) {
      kept(from, written, readHolds, tr("Saved in {file}", { file: recording }), so);
    },
    save,
    download,
    discard() {
      const made = tell.asked();
      return inTurn(() => discard(made));
    },
    inTurn,
    putBack,
    settled,
    async read() {
      await read();
      await settled();
      readHolds = holds();
      return text;
    },
    decode(tables) {
      const made = tell.asked();
      const decoding = async () => {
        if (!(await read())) return;
        const refused = await attempt(() => ({ op: "decode", tables }), made);
        if (refused) unwritten(refused.why);
      };
      return take(decoding());
    },
    shaped() {
      if (text !== null) renderList();
    },
    tables() {
      return decodeTables;
    },
    roles: () => roles,
    overlays: () => overlays,
    laid: () => laid,
    views,
    get expected() {
      return { expected: opens.expected, expected_kinds: opens.expected_kinds };
    },
    get holds() {
      return !blank();
    },
    get agents() {
      return { gone, left: resolved.flatMap((a) => (isAgents(a.source) && !gone.includes(a.id) ? [a.id] : [])) };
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
      view[WRITING](null);
      views.close();
      worker.end();
    },
  };
}
