import { indexAnnotations, NO_DECODE, NONE_DECLARED, placedAmong, readable, type Annotation, type Decode, type Declared, type Resolved, type Sidecar } from "../annotations.ts";
import { parseSeries } from "../attributes.ts";
import { onFaceChange, onFontsLoaded, onPixelRatioChange } from "../face.ts";
import { takeEarly } from "../host.ts";
import { resolvePalette, type Palette } from "../palette.ts";
import type { Colour } from "../roles.ts";
import { absolute, annotationsFor, annotationsFromText, bundledIn, infoFor, keepOpen, LINGER_MS, sourceFor, type BundledRead } from "../registry.ts";
import { formatCount } from "../readouts.ts";
import { trMarkup, inEnglish, tr, trMark, trN } from "../tr.ts";
import { named, type RecordingInfo, type Source } from "../source.ts";
import { STALL_MS } from "../render/plot.ts";
import { HOST_TEXT } from "./summary-style.ts";

export const SHARED_CSS = `
:host { display: block; ${HOST_TEXT} }
:host([hidden]) { display: none; }
/* Important, because a page's ::part() rule giving a part its display otherwise beats this one. */
[hidden] { display: none !important; }
.probe { display: none; }
button, select { font: inherit; font-size: 13px; line-height: 1.2; color: var(--ink, CanvasText); background: transparent;
  border: 1px solid var(--rule, GrayText); border-radius: 6px; padding: 3px 9px; min-height: 26px; cursor: pointer; }
select { padding-right: 4px; background: var(--raised, Canvas); }
button:hover, select:hover { background: var(--wash, color-mix(in srgb, CanvasText 12%, transparent)); }
button:disabled { opacity: .45; cursor: default; background: transparent; }
:focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 2px; }
.notice { margin: 4px 0 0; padding: 1px 8px; font-size: 12px; line-height: 1.4; color: var(--attention-ink, CanvasText);
  border-left: 2px solid var(--attention-ink, CanvasText); }
.figures { font-family: var(--font-figures, ui-monospace, monospace); font-stretch: var(--figures-stretch, normal);
  font-weight: var(--figures-weight, 500); font-variant-numeric: tabular-nums; font-size: 12px; }
`;

/** An element that draws, on paper: with its background, which a browser leaves out unless told, and
 * the plot at `plot`, drawn `--drawn` wide for the screen, scaled down to the box at `box`. The
 * tan(atan2()) divides one length by the other. */
export const printCss = (box: string, plot: string) => `@media print {
  :host { print-color-adjust: exact; -webkit-print-color-adjust: exact; background: var(--page, Canvas); }
  ${box} { container-type: inline-size; }
  ${plot} { zoom: min(1, tan(atan2(100cqw, var(--drawn, 100cqw)))); }
}`;

/** The pointer's reading over a plot, at `selector`: a box that follows the pointer, as a view's
 * timeline and a persistence view draw it. */
export const readingCss = (selector: string) => `${selector} { position: absolute; left: 0; top: 0; z-index: 1; pointer-events: none; padding: 3px 7px;
  border-radius: 5px; background: var(--raised, Canvas); border: 1px solid var(--hair, GrayText); color: var(--ink, CanvasText);
  font-size: 12px; line-height: 1.4; white-space: nowrap; font-variant-numeric: tabular-nums; }
${selector} .swatch { vertical-align: -1px; margin-right: 6px; }`;

/** An analog row's value scale over its names column, a view's or a persistence view's. Nothing in
 * it is selectable: a double click would select what a press and drag then carries off as the
 * browser's own drag, cancelling the gesture. */
export const SCALE_CSS = `.scale { position: absolute; left: 0; cursor: grab; touch-action: none; user-select: none; -webkit-user-select: none; }
.scale.dragging { cursor: grabbing; }
.scale:focus-visible { outline-offset: -2px; border-radius: 4px; }`;

/** A press that moves this far, in CSS pixels, is a drag rather than a click. */
export const DRAG_PX = 4;

/** Said once a tap has placed cursor A, which places nothing else: the next tap places B. */
export const TAP_AGAIN = trMark("Tap again to place B");

/** The key that turns the wheel into a zoom: Cmd on Apple's systems, Ctrl elsewhere. */
export function zoomKey(): "Cmd" | "Ctrl" {
  const nav = navigator as Navigator & { userAgentData?: { platform?: string } };
  return /mac|iphone|ipad/i.test(nav.userAgentData?.platform || navigator.platform) ? "Cmd" : "Ctrl";
}

export interface Loaded {
  readonly src: URL;
  readonly source: Source;
  readonly info: RecordingInfo;
  readonly annotations: Resolved;
}

/** The reads `sidecarAhead` started, by sidecar and recording, until `readAnnotations` takes one. */
const ahead = new Map<string, Promise<Sidecar>>();

/** Starts the read of the sidecar at `annotations` beside the recording's head, not after it.
 * `loadAnnotations` takes it, read, under way or failed: a sidecar that fails is fetched once, and
 * its problem comes from that call. */
export function sidecarAhead(src: string, annotations: string | null): void {
  if (annotations === null) return;
  const [at, recording] = [absolute(annotations), absolute(src)];
  const read = annotationsFor(at, recording);
  read.catch(() => {});
  ahead.set(`${at.href}\n${recording.href}`, read);
}

/** The read `sidecarAhead` started for this sidecar and recording, taken once whatever came of it;
 * else a read of its own, which the registry shares while it is under way or once it has read. */
function sidecarRead(at: URL, recording: URL): Promise<Sidecar> {
  const key = `${at.href}\n${recording.href}`;
  const early = ahead.get(key);
  ahead.delete(key);
  return early ?? annotationsFor(at, recording);
}

/** The recording at `src` without its annotations: what a first draw needs. */
export async function loadHead(src: string): Promise<Omit<Loaded, "annotations">> {
  const url = absolute(src);
  const [source, info] = await Promise.all([sourceFor(url), infoFor(url)]);
  return { src: url, source, info };
}

/**
 * The recording's sidecar: the hand-written file's `text` when given, with its includes beside
 * `annotations`; else the file at `annotations`; else the bundled one, as far as it is read: those
 * of its annotations ticks `span` meet, with any read before, or every one where `span` is null.
 * Problems are in `errors`, and so is each annotation left out for naming a channel this version
 * can't read; what a later minor version holds that this reader leaves out is in `notes`.
 */
export async function loadAnnotations(recording: URL, annotations: string | null, text: string | null, span: readonly [number, number] | null = null): Promise<Resolved> {
  try {
    return await readAnnotations(recording, annotations, text, span);
  } catch (e) {
    return indexAnnotations([], [e instanceof Error ? e.message : String(e)]);
  }
}

/** What each read of a bundled sidecar resolves to: one index of it for every element. */
const resolved = new WeakMap<BundledRead, Promise<Resolved>>();

/** As `loadAnnotations`, rejecting where they don't read: a read of more of a bundled sidecar
 * that fails leaves what was read before. */
export async function readAnnotations(recording: URL, annotations: string | null, text: string | null, span: readonly [number, number] | null): Promise<Resolved> {
  if (annotations || text !== null) return resolve(recording, annotations, text, null);
  const read = await bundledIn(recording, span);
  if (!read) return resolve(recording, null, null, null);
  let r = resolved.get(read);
  if (!r) {
    resolved.set(read, (r = resolve(recording, null, null, read)));
    r.catch(() => resolved.delete(read));
  }
  return r;
}

/** The sidecar at `annotations`, or whose hand-written file is `text`, or bundled as far as `read`. */
async function resolve(recording: URL, annotations: string | null, text: string | null, read: BundledRead | null): Promise<Resolved> {
  let list: Annotation[];
  let declared: Declared = NONE_DECLARED;
  let decode: Decode = NO_DECODE;
  const errors: string[] = [];
  let notes: readonly string[] = [];
  let partial = false;
  const at = annotations ? absolute(annotations) : null;
  if (text !== null || at) {
    const sidecar = text !== null ? await annotationsFromText(text, at, recording) : await sidecarRead(at!, recording);
    list = sidecar.annotations;
    declared = sidecar;
    decode = { analyses: sidecar.analyses ?? [], pending: sidecar.pending ?? [], generators: sidecar.generators ?? [] };
    // Not spread into a call: there can be more than its arguments take.
    for (const p of sidecar.problems ?? []) errors.push(p);
    notes = sidecar.notes ?? [];
  } else {
    list = read?.annotations ?? [];
    declared = read?.declared ?? NONE_DECLARED;
    decode = { analyses: read?.analyses ?? [], pending: read?.pending ?? [], generators: read?.generators ?? [] };
    // Not spread into a call: there can be more than its arguments take.
    for (const p of read?.problems ?? []) errors.push(p);
    notes = read?.notes ?? [];
    partial = read !== null && !read.complete;
  }
  const kept = readable(list, (await infoFor(recording)).channels, errors);
  decode = { ...decode, pending: placedAmong(decode.pending, list, kept) };
  const shown = new Set(kept);
  return {
    ...indexAnnotations(kept, errors, partial, { roles: declared.roles, view: declared.view, overlays: declared.overlays, persistences: declared.persistences, called: declared.called }, notes, decode),
    unread: list.filter((a) => !shown.has(a)),
  };
}

/** The most of a sidecar's problems, and of its notes, that take a line each in the console. */
const LINES = 100;

export abstract class TickwaveElement extends HTMLElement {
  protected readonly root: ShadowRoot;
  readonly #probe: HTMLSpanElement;
  protected palette: Palette | null = null;
  #unsubscribe: (() => void)[] = [];
  #queued = false;
  #reportedErrors = new Set<string>();
  #notes = new Set<string>();
  #waiting: string | null = null;
  /** While the element is off the page, until `left`. */
  #leaving: ReturnType<typeof setTimeout> | undefined;

  constructor(css: string, html: string) {
    super();
    this.root = this.attachShadow({ mode: "open" });
    this.root.innerHTML = `<style>${SHARED_CSS}${css}</style><span class="probe" aria-hidden="true"></span>${html}`;
    trMarkup(this.root);
    this.#probe = this.root.querySelector(".probe")!;
  }

  connectedCallback(): void {
    takeEarly(this, (e) => this.fail(e));
    clearTimeout(this.#leaving);
    if (this.drawsWithPalette) {
      this.#unsubscribe.push(
        onFaceChange(() => this.faceTurned()),
        onFontsLoaded(() => this.fontsChanged()),
        onPixelRatioChange(() => this.pixelRatioChanged()),
      );
    }
    this.refreshPalette();
    this.queueUpdate();
  }

  /** Whether the element draws in the page's colours. One that only holds text, as a reference
   * does, reads none of them: a page of fifty references costs nothing on a face change. */
  protected get drawsWithPalette(): boolean {
    return true;
  }

  disconnectedCallback(): void {
    for (const u of this.#unsubscribe.splice(0)) u();
    this.showsRecording(null);
    this.#leaving = setTimeout(() => this.left(), LINGER_MS);
  }

  /** The element has been off the page as long as a recording nothing shows stays open: what a
   * worker keeps for it goes, and `update` asks for it again where it comes back. */
  protected left(): void {}

  /** The recording the element keeps open, and what lets it go. */
  #kept: { readonly src: string; readonly letGo: () => void } | null = null;

  /** Keeps the recording at `src` open, as the element shows it, in place of the one before; null
   * for none. */
  protected showsRecording(src: string | null): void {
    const url = src === null ? null : absolute(src);
    if (this.#kept?.src === url?.href) return;
    this.#kept?.letGo();
    this.#kept = url && { src: url.href, letGo: keepOpen(url) };
  }

  attributeChangedCallback(name: string, old: string | null, value: string | null): void {
    if (old === value) return;
    if (name === "series") this.refreshPalette();
    this.queueUpdate();
  }

  /** Coalesces attribute changes made together into one update. */
  protected queueUpdate(): void {
    if (this.#queued) return;
    this.#queued = true;
    queueMicrotask(() => {
      this.#queued = false;
      if (this.isConnected) this.update();
    });
  }

  protected abstract update(): void;

  /** Sets attribute `name`, or removes it for null, and for what a framework sets in null's place:
   * undefined, or an empty text. */
  protected reflect(name: string, value: string | null | undefined): void {
    if (value === null || value === undefined || value === "") this.removeAttribute(name);
    else this.setAttribute(name, value);
  }

  /** The series name, from this element or the one it borrows a recording from. Not `series`: a
   * framework sets a property where the element has one of an attribute's name. */
  protected get seriesNamed(): string | null {
    return parseSeries(this.getAttribute("series"));
  }

  /** The trace colour the recording stores (ANNOTATIONS.md, "The stored view"), under the
   * page's: an element that has read its sidecar gives it. */
  protected get storedColour(): Colour | null {
    return null;
  }

  /** The stored colour last read, so the palette is read again only when it changes. */
  #stored: Colour | null = null;

  protected refreshPalette(): void {
    if (!this.isConnected || !this.drawsWithPalette) return;
    this.#stored = this.storedColour;
    this.palette = resolvePalette(this.#probe, this.seriesNamed, this.#stored);
    this.paletteChanged();
  }

  /** What `draw` gives with the colours for paper: the page's by day, on white. A page whose colours stay
   * dark by day has its own, on its own ground. */
  protected byDay<T>(draw: (palette: Palette) => T): T {
    const had = ["data-face", "style"].map((name) => [name, this.getAttribute(name)] as const);
    this.dataset.face = "day";
    this.style.colorScheme = "light";
    try {
      const palette = resolvePalette(this.#probe, this.seriesNamed, this.#stored);
      return draw(palette.night ? palette : { ...palette, page: "#fff", surface: "#fff" });
    } finally {
      for (const [name, value] of had) value === null ? this.removeAttribute(name) : this.setAttribute(name, value);
    }
  }

  /** Reads the palette again where the stored colour changed: a sidecar that arrived, or another. */
  protected storedColourChanged(): void {
    const c = this.storedColour;
    if (c?.day === this.#stored?.day && c?.night === this.#stored?.night) return;
    this.refreshPalette();
  }

  protected abstract paletteChanged(): void;

  /** The page's face has turned (face.ts): the colours are read again. */
  protected faceTurned(): void {
    this.refreshPalette();
  }

  protected pixelRatioChanged(): void {
    this.paletteChanged();
  }

  protected fontsChanged(): void {
    this.paletteChanged();
  }

  /**
   * Reports a problem once: as `tickwave-error`, in the console, and in a short notice in the
   * element, so a page's author sees it. The element goes on with what it has.
   */
  protected fail(e: unknown): void {
    const message = e instanceof Error ? e.message : String(e);
    if (!this.#report(e, message)) return;
    this.#log((m) => console.warn(m), [message]);
    this.#showNotice();
  }

  /** Counts a problem in, and fires its event; false where it is reported already. */
  #report(error: unknown, message: string): boolean {
    if (this.#reportedErrors.has(message)) return false;
    this.#reportedErrors.add(message);
    this.dispatchEvent(new CustomEvent("tickwave-error", { detail: { message, error }, bubbles: true, composed: true }));
    return true;
  }

  /** Gives the console each of `lines` with the element's name, those past `LINES` in one message. */
  #log(say: (message: string) => void, lines: readonly string[]): void {
    const tag = `<${this.localName}${this.id ? ` id="${this.id}"` : ""}>`;
    for (const m of lines.slice(0, LINES)) say(`${tag}: ${m}`);
    if (lines.length > LINES) say(`${tag}: ${lines.length - LINES} more:\n${lines.slice(LINES).join("\n")}`);
  }

  /** What the sidecar read last left out, and why, and what else it had to say. */
  #sidecarSaid: Pick<Resolved, "errors" | "notes"> = { errors: [], notes: [] };

  /**
   * Reports each of the problems a sidecar was read with, and says each of its notes: something the
   * reader should know that is not a problem, in the console, and in the notice where no problem is.
   * Those of the read before that this one no longer has are forgotten. A sidecar can have a great
   * many, so the notice changes once, after them all.
   */
  protected reportSidecar({ errors, notes }: Resolved): void {
    const [problems, said] = [new Set(errors), new Set(notes)];
    for (const m of this.#sidecarSaid.errors) if (!problems.has(m)) this.#reportedErrors.delete(m);
    for (const m of this.#sidecarSaid.notes) if (!said.has(m)) this.#notes.delete(m);
    this.#sidecarSaid = { errors, notes };
    const found = [...problems].filter((m) => this.#report(named("TickwaveSidecarError", m), m));
    const told = [...said].filter((m) => !this.#notes.has(m));
    for (const m of told) this.#notes.add(m);
    this.#log((m) => console.warn(m), found);
    this.#log((m) => console.info(m), told);
    this.#showNotice();
  }

  /** Forgets the problems and notes reported so far: a notice is about the recording or sidecar it
   * came from, and a new one starts without it. */
  protected clearProblems(): void {
    this.#attributeProblems.clear();
    this.#reportedErrors.clear();
    this.#notes.clear();
    this.#leftOut = null;
    this.#showNotice();
  }

  /** Forgets one problem, once what it was about has gone. */
  protected forgetProblem(message: string): void {
    if (this.#reportedErrors.delete(message)) this.#showNotice();
  }

  /** How many reads that failed so are being made again, by why. */
  readonly #failing = new Map<string, number>();
  #landed: (() => void)[] = [];

  /** `source` for all that the element reads but its rows: a read that the server fails is made again
   * until it lands, the notice saying why meanwhile, as long as the element shows it, by `wanted`. */
  protected insisting(source: Source, wanted: () => boolean): Source {
    const by = {
      failed: (e: Error) => {
        this.#failing.set(e.message, (this.#failing.get(e.message) ?? 0) + 1);
        this.fail(e);
      },
      over: (m: string) => {
        const left = this.#failing.get(m)! - 1;
        if (left > 0) return void this.#failing.set(m, left);
        this.#failing.delete(m);
        this.forgetProblem(m);
        if (this.#failing.size === 0) for (const f of this.#landed.splice(0)) f();
      },
      wanted: () => this.isConnected && wanted(),
    };
    return source.insisting?.(by) ?? source;
  }

  /** Resolves once no read that failed is still being made again (`insisting`). */
  protected landed(): Promise<void> {
    return this.#failing.size === 0 ? Promise.resolve() : new Promise((resolve) => this.#landed.push(resolve));
  }

  /** The problem said of each attribute's value, by the attribute's name. */
  readonly #attributeProblems = new Map<string, string>();

  /** Says `problem` of attribute `name`'s value, in place of what was said of the value before it;
   * with null, that is forgotten. */
  protected attributeProblem(name: string, problem: string | null): void {
    const was = this.#attributeProblems.get(name) ?? null;
    if (was === problem) return;
    if (was !== null) this.forgetProblem(was);
    this.#attributeProblems.delete(name);
    if (problem === null) return;
    this.#attributeProblems.set(name, problem);
    this.fail(new Error(problem));
  }

  /** Says a read has run `ms` and is still going, or with null that none is. A problem or a note
   * comes first. */
  protected waiting(ms: number | null): void {
    this.#waiting = ms === null ? null : tr("Still loading after {n} s.", { n: ms / 1000 });
    this.#showNotice();
  }

  /** The open under way that `opening` says of. */
  #opening: Promise<unknown> | null = null;

  /** Says that `head`, a recording's open, is still going once it has run as long as a read of an
   * open one that says so. */
  protected opening(head: Promise<unknown>): void {
    this.#opening = head;
    const timer = setTimeout(() => this.#opening === head && this.waiting(STALL_MS), STALL_MS);
    const done = () => {
      clearTimeout(timer);
      if (this.#opening !== head) return;
      this.#opening = null;
      this.waiting(null);
    };
    head.then(done, done);
  }

  /** What the element says of rows it can't draw; null where it draws them all. */
  #leftOut: string | null = null;

  /** Says how many of its rows the element draws, where they don't all fit in a canvas: in the
   * console, and in the notice as a note is. Called at each layout. */
  protected rowsDrawn({ rows, of }: { readonly rows: readonly unknown[]; readonly of: number }): void {
    const shows = (): string => {
      const given = { n: formatCount(rows.length), total: formatCount(of) };
      return this.localName === "tickwave-inset" ? trN(of, "This inset shows the first {n} of {total} rows.", given) : trN(of, "This view shows the first {n} of {total} rows.", given);
    };
    const say = rows.length < of ? shows() : null;
    if (say === this.#leftOut) return;
    this.#leftOut = say;
    if (say) this.#log((m) => console.info(m), [inEnglish(shows)]);
    this.#showNotice();
  }

  #showNotice(): void {
    const notice = this.root.querySelector(".notice") as HTMLElement | null;
    if (!notice) return;
    const problems = [...this.#reportedErrors].flatMap((m) => m.split("\n")).filter(Boolean);
    const shown = problems.length > 0 ? problems : [...(this.#leftOut ? [this.#leftOut] : []), ...this.#notes];
    notice.hidden = shown.length === 0 && this.#waiting === null;
    notice.textContent =
      shown.length === 0
        ? (this.#waiting ?? "")
        : shown.length === 1
          ? shown[0]
          : problems.length > 0
            ? trN(shown.length - 1, "{why} (and {n} more problem; see the console)", "{why} (and {n} more problems; see the console)", { why: shown[0], n: shown.length - 1 })
            : trN(shown.length - 1, "{why} (and {n} more note; see the console)", "{why} (and {n} more notes; see the console)", { why: shown[0], n: shown.length - 1 });
  }

  /** False where the page cancelled it, for an event it can. */
  protected emit(name: string, detail: unknown, cancelable = false): boolean {
    return this.dispatchEvent(new CustomEvent(name, { detail, bubbles: true, composed: true, cancelable }));
  }

  /** The persistence views last told, as JSON; null before the first since `forgetPersistences`. */
  #persistencesTold: string | null = null;

  /** Tells the page `persistences`, the element's property as it is now, with
   * `tickwave-persistences`: the first time since `forgetPersistences`, and again whenever a table's
   * id or label, or their order, has changed since. Called once the sidecar is read, and after each
   * change to what the element shows of it. */
  protected tellPersistences(persistences: { id: string; label: string }[]): void {
    const told = JSON.stringify(persistences);
    if (told === this.#persistencesTold) return;
    this.#persistencesTold = told;
    this.emit("tickwave-persistences", { persistences });
  }

  /** Another recording or sidecar: its first read is told even where it lists none. */
  protected forgetPersistences(): void {
    this.#persistencesTold = null;
  }
}
