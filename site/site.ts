// tickwave's site: the Open page, where a recording opens, or a capture converts and opens. Built by
// web/scripts/site.ts; "tickwave" is the tickwave.js beside this script. The project's face.js and
// header.js run the header.

import { bundledSidecar, previewMerge, readSidecar, recordingInfo, registerFile, type ChannelShape, type MergedSource, type RecordingInfo, type TickwaveView } from "tickwave";
import { channelsText, parseWindow } from "../web/src/attributes.ts";
import { fileNameOf } from "../web/src/names.ts";
import { channelStart, readingStep } from "../web/src/source.ts";
import { toTicks } from "../web/src/time.ts";
import { githubAttachment } from "./attachment.ts";
import { MERGE_NOT_READY, SELECT_FIRST, addedUnopened, alignLabel, badTime, besideFacts, captureFacts, captureName, channelAbout, failed, inputName, mergeReport, mergedName, mergingFacts, mergingHeading, metaOf, noChannels, notAdded, notMerged, notesIn, passCount, passLabel, recordingAbout, removeLabel, settingTime, skippedIn, stored, takenProblem, ticksOf, timeOf, took, trimmed, unread, unreadToAdd } from "./capture.ts";
import { explanation } from "./explain.ts";
import { recordingFacts } from "./facts.ts";
import { RECORDING, SIDECAR, ZIP, added, besideCapture, capture as captureFiles, pickTitle, taken, type CaptureFiles, type Member } from "./files.ts";
import { linkQuery, stretch, type Linked } from "./link.ts";
import { mergeSettings as mergeChoice, type MergingRow } from "./merge-settings.ts";
import type { Analysis } from "../web/src/annotations.ts";
import { carriedText, carry, opening, windowIn, type Kept, type Note, type Opening, type Saved } from "./carry.ts";
import { timeText } from "./editor-fields.ts";
import { takeSetup, type Setup } from "./setup.ts";
import { deriveForm, derivedAbout, operands, renamed } from "./derive.ts";
import { attachEditor, edited, newSidecar, type Editor, type Sidecar } from "./editor.ts";
import { answerAt, told } from "./viewing.ts";
import { MENU_CSS, Menu, type MenuItem } from "../web/src/elements/menu.ts";
import { DEFAULTS, type ChannelInfo, type Derive, type Described, type FromWorker, type MergeInput, type MergeSettings, type Settings, type SourceKind, type ToWorker } from "../web/src/convert/protocol.ts";

const byId = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

/** The most lines a list of problems shows. */
const LISTED = 100;

/** Says what went wrong in `box`: a lead sentence, and a list under it, with how many more there are
 * past `LISTED`. */
function problems(box: HTMLElement): { say: (lead: string, items?: string[]) => void; clear: () => void } {
  return {
    say(lead, items = []) {
      box.replaceChildren();
      box.append(Object.assign(document.createElement("p"), { textContent: lead }));
      if (items.length > 0) {
        const ul = document.createElement("ul");
        for (const item of items.slice(0, LISTED)) ul.append(Object.assign(document.createElement("li"), { textContent: item }));
        box.append(ul);
        const more = items.length - LISTED;
        if (more > 0) box.append(Object.assign(document.createElement("p"), { textContent: `And ${more} more.` }));
      }
      box.hidden = false;
    },
    clear() {
      box.hidden = true;
      box.replaceChildren();
    },
  };
}

/** A recording's facts as a definition list. */
function showFacts(facts: HTMLElement, info: RecordingInfo, name: string): void {
  facts.replaceChildren(...recordingFacts(info, name).flatMap(([k, v]) => [Object.assign(document.createElement("dt"), { textContent: k }), Object.assign(document.createElement("dd"), { textContent: v })]));
}

/** Tells the reader that a program read what the page shows (`tickwave viewing`): the mark by Edit
 * annotations, from the first time until the page closes, and a line of the details. */
function readBy(facts: HTMLElement): { line(): void; read(): void } {
  let last: string | null = null;
  const line = () => {
    const dd = facts.querySelector("dd.read-by") ?? Object.assign(document.createElement("dd"), { className: "read-by" });
    if (!dd.parentElement) facts.append(Object.assign(document.createElement("dt"), { textContent: "Read by programs" }), dd);
    dd.textContent = last === null ? "Not since the page opened" : `Last at ${last}, by tickwave viewing`;
  };
  return {
    line,
    read() {
      last = new Date().toTimeString().slice(0, 8);
      const said = `A program on this computer has read what this page shows. Last at ${last}.`;
      const mark = byId("read-mark");
      mark.classList.add("on");
      mark.setAttribute("aria-label", said);
      mark.title = said;
      line();
    },
  };
}

/** The files of a dropped folder, read from its entries; or the dropped files themselves. */
async function dropped(data: DataTransfer): Promise<{ files: File[]; folder: string | null }> {
  const entries = [...data.items].map((i) => i.webkitGetAsEntry()).filter((e): e is FileSystemEntry => e !== null);
  const dir = entries.length === 1 && entries[0].isDirectory ? (entries[0] as FileSystemDirectoryEntry) : null;
  if (!dir) return { files: [...data.files], folder: null };
  const reader = dir.createReader();
  const all: FileSystemEntry[] = [];
  for (;;) {
    const batch = await new Promise<FileSystemEntry[]>((resolve, reject) => reader.readEntries(resolve, reject));
    if (batch.length === 0) break;
    all.push(...batch);
  }
  const files = await Promise.all(
    all.filter((e) => e.isFile).map((e) => new Promise<File>((resolve, reject) => (e as FileSystemFileEntry).file(resolve, reject))),
  );
  return { files, folder: dir.name };
}

/** The most KiB a block aims for, as the command line's `--block-kib` takes. */
const MAX_BLOCK_KIB = 2048;
/** The ends of the names the page opens: a zip's files are taken by them. */
const OPENED = [".tickwave", ".toml", ".jsonl", ".sr", ".vcd", ".bin", ".csv"];

/** A capture's conversion: the recording, the codes found, how long it took, and the settings. */
interface Conversion {
  file: File;
  codes: [string, number | null][];
  seconds: number;
  settings: Settings;
}

/** The Open page: a recording by its address or from files, or a capture converted here and opened. */
function openPage(): void {
  const form = byId<HTMLFormElement>("by-url");
  const srcField = form.elements.namedItem("src") as HTMLInputElement;
  const sidecarField = form.elements.namedItem("annotations") as HTMLInputElement;
  const filesInput = byId<HTMLInputElement>("files");
  const folderInput = byId<HTMLInputElement>("folder");
  const drop = byId("drop");
  const opener = byId<HTMLDetailsElement>("opener");
  const settingsForm = byId<HTMLFormElement>("settings");
  const rows = byId("channels");
  const takeAll = byId("take-all");
  const skippedBox = byId("skipped");
  const rateRow = byId("rate-row");
  const rateField = byId<HTMLInputElement>("rate");
  const running = byId("running");
  const bar = byId<HTMLProgressElement>("bar");
  const stage = byId("stage");
  const saving = byId("saving");
  const save = byId<HTMLButtonElement>("save");
  const found = byId("found");
  const facts = byId("facts");
  const share = byId("share");
  const here = byId("view");
  const tables = byId("tables");
  const table = byId<HTMLSelectElement>("table");
  const attached = byId("attached");
  const attachedLink = byId<HTMLAnchorElement>("attached-link");
  const attachedFile = byId<HTMLInputElement>("attached-file");
  const pick = byId("pick");
  const pickList = byId("pick-list");
  const adding = byId("adding");
  const addFiles = byId<HTMLInputElement>("add-files");
  const addFolder = byId<HTMLInputElement>("add-folder");
  const { say, clear } = problems(byId("problem"));
  /** Served by `tickwave open`, which names the recording by an address that lasts as long as it runs. */
  const local = new URLSearchParams(location.search).has("local");
  /** Where `tickwave open` takes the sidecar's hand-written file back. */
  const saveTo = local ? new URLSearchParams(location.search).get("save") : null;
  let editor: Editor | null = null;
  const programs = local ? readBy(facts) : null;

  // The menus of the page's split controls, as the view's are.
  document.head.append(Object.assign(document.createElement("style"), { textContent: MENU_CSS }));
  /** A split control's ▾, by its place: a menu named `name` of `items`. */
  const splitMenu = (place: string, name: string, items: () => readonly MenuItem[]) => {
    const m = new Menu(place, name, items, () => null);
    m.button.textContent = "▾";
    m.button.classList.add("button");
    byId(`${place}-more`).replaceChildren(m.button, m.list);
    return m;
  };

  /** Counts the recordings asked for: one asked for later makes an earlier one's answer stale. */
  let opened = 0;
  /** Counts what the reader chose or dropped, likewise: a recording is read before it opens. */
  let asked = 0;
  let kind: SourceKind = "saleae";
  let files: File[] = [];
  /** The recording's name, without .tickwave: the export's folder, or the capture file's. */
  let stem = "capture";
  let channels: ChannelInfo[] = [];
  /** Each source channel's name in the recording onStage, as the last conversion named it. */
  let shownNames = new Map<string, string>();
  let recordingTimebase: { num: number; den: number } | null = null;
  /** The view of the recording converted here, which the table's moves and trims shape. */
  let shapedView: TickwaveView | null = null;
  let worker: Worker | null = null;
  /** The capture converted whole, every channel under its own name: what the view shapes, and
   * what Save keeps when nothing is changed. */
  let capture: Conversion | null = null;
  /** The recording Save keeps once the page shows what was saved. */
  let result: File | null = null;
  /** The hand-written file `result` holds, where Save put one in it. */
  let resultHand: string | null = null;
  /** The window `result` opens on, as `windowIn` gives it. */
  let resultWindow: [number, number] | null = null;
  /** The capture's channels, as the converter last described them. */
  let lastDescribed: Described | null = null;
  /** The capture as converted whole, as the view shaping it reads it. */
  let captureInfo: RecordingInfo | null = null;
  /** The capture's hand-written notes at the last Save, which it shows again when shaped again. */
  let captureNotes: File | null = null;
  /** The capture's channels that a setup it took hides: the recording Save writes opens without
   * them, though the view shaping it shows them. */
  let setupHides: ReadonlySet<string> = new Set();

  /** Where a capture a merge takes came from: what shapes it alone again, once it is the only one left. */
  interface FromCapture {
    kind: SourceKind;
    files: File[];
    described: Described;
    converted: Conversion;
    /** `[name, new name]`, null for one not taken: the channels worked out on it that a merge
     * doesn't take under their own names, as the table had them. */
    added: [string, string | null][];
  }
  /** A recording a merge takes: a capture's first conversion, or a recording from this computer. */
  interface Input {
    /** As the page names it: an export's folder, or the file's name. Unique among the inputs. */
    name: string;
    /** The file's name without its extension, which prefixes a channel name an earlier input took. */
    stem: string;
    file: File;
    /** Its sidecar's files, where they came with it. */
    sidecar: File[];
    src: string;
    info: RecordingInfo;
    from: FromCapture | null;
  }
  /** The recording the stage shows, where it is one from this computer that another can join. */
  let onStage: { name: string; file: File; sidecar: File[]; from: FromCapture | null } | null = null;
  /** The recordings being merged, two or more; empty otherwise. */
  let inputs: Input[] = [];
  /** Their preview, which the view shapes. */
  let merged: MergedSource | null = null;

  /** Takes back what the job under way was started for, where it ends with nothing made. */
  let undo: (() => void) | null = null;
  const end = () => {
    worker?.terminate();
    worker = null;
    const taken = undo;
    undo = null;
    taken?.();
  };
  const idle = () => {
    running.hidden = true;
    settingsForm.inert = false;
    save.removeAttribute("aria-disabled");
  };
  /** Whether the page is a viewer: the recording fills the window, under a bar that opens another.
   * Otherwise it is the page's words and the forms that open one. */
  const fill = (on: boolean) => {
    document.documentElement.classList.toggle("opened", on);
    byId(on ? "bar-open" : "forms").append(opener);
    opener.open = !on;
  };
  if (document.documentElement.classList.contains("opened")) fill(true);

  // Beside the plot: a capture's channels, or the notes' editor in their place while it is open.
  const showChannels = byId<HTMLButtonElement>("show-channels");
  let channelsShut = false;
  const beside = () => {
    const editing = !byId("editor").hidden;
    const shown = !settingsForm.hidden && !channelsShut && !editing;
    settingsForm.classList.toggle("shut", !shown);
    showChannels.hidden = settingsForm.hidden;
    showChannels.setAttribute("aria-expanded", String(shown));
  };
  for (const el of [settingsForm, byId("editor")]) new MutationObserver(beside).observe(el, { attributes: true, attributeFilter: ["hidden"] });
  showChannels.addEventListener("click", () => {
    channelsShut = showChannels.getAttribute("aria-expanded") === "true";
    if (!byId("editor").hidden) byId("edit").click();
    beside();
  });

  // What the bar's buttons drop down goes away at a press elsewhere and at Escape.
  const sheetsOpen = () => [...document.querySelectorAll<HTMLDetailsElement>(".opened .drop-down[open]")];
  document.addEventListener("pointerdown", (e) => {
    for (const d of sheetsOpen()) if (!d.contains(e.target as Node)) d.open = false;
  });
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape" || e.defaultPrevented) return;
    for (const d of sheetsOpen()) {
      if (d.contains(document.activeElement)) d.querySelector("summary")!.focus();
      d.open = false;
    }
  });

  /** Puts away whatever the page was showing or doing, for what was just asked. */
  const reset = () => {
    opened++;
    editor?.close();
    editor = null;
    shapedView = null;
    end();
    idle();
    clear();
    settingsForm.hidden = true;
    stage.hidden = true;
    adding.hidden = true;
    tables.hidden = true;
    here.replaceChildren();
  };

  /** A recording opened by its address: what the page's address and its link to share name, but
   * for the persistence view, which `relink` adds as the view shows it. Null for files from this
   * computer. */
  let linked: Linked | null = null;
  /** The window the view opened at by itself, which its address needn't name. */
  let stood: { start: number; end: number } | null = null;
  const address = (): Linked => ({ ...linked!, persistence: here.querySelector("tickwave-view")?.getAttribute("persistence") });
  const relink = () => {
    if (!linked) return;
    history.replaceState(null, "", `?${linkQuery(address())}${local ? "&local" : ""}`);
    shareLink();
  };
  /** Share's link: the page's address over the stretch the view shows now. */
  function shareLink(): void {
    if (!linked) return;
    const at = here.querySelector<TickwaveView>("tickwave-view")?.window;
    const moved = at && stood && (at.start !== stood.start || at.end !== stood.end);
    const q = linkQuery({ ...address(), ...(moved && { window: stretch(at) }) });
    const href = new URL(`?${q}${local ? "&local" : ""}`, location.href).href;
    share.replaceChildren("A link to this view: ", Object.assign(document.createElement("a"), { href, textContent: href }));
  }
  const shareBy = share.closest("details")!;
  shareBy.addEventListener("toggle", () => shareBy.open && shareLink());

  // The view's persistence view, chosen among its sidecar's tables, or none: the timeline.
  table.addEventListener("change", () => {
    const view = here.querySelector("tickwave-view");
    if (!view) return;
    if (table.value) view.setAttribute("persistence", table.value);
    else view.removeAttribute("persistence");
    relink();
  });

  /** Opens `src`, with its sidecar at `annotations` or a local recording's own, at annotation `at`
   * if one is given, over `span` ("1000 2000" in ticks, or times) if that is, showing persistence
   * view `persistence` if that is. A converted recording shows with its Save button, which takes
   * the focus; another, its view. */
  async function open(
    src: string,
    annotations: string | null,
    name: string,
    link: boolean,
    converted?: (view: TickwaveView) => void,
    at: string | null = null,
    span: string | null = null,
    hand: File | null = null,
    extra: Pick<Sidecar, "moved" | "held" | "written"> = {},
    persistence: string | null = null,
  ): Promise<void> {
    const attachment = link ? githubAttachment(src) : null;
    if (attachment !== null) {
      showAttached(src, attachment);
      return;
    }
    reset();
    fill(true);
    // A converted capture keeps its settings in view, to convert again with others.
    settingsForm.hidden = !converted;
    const token = opened;
    let info: RecordingInfo;
    try {
      info = await recordingInfo(src);
    } catch (e) {
      if (token === opened) {
        say(converted ? `The recording was made, but it won't open: ${e instanceof Error ? e.message : e}` : explain(e, src, name));
        fill(false);
      }
      return;
    }
    if (token !== opened) return;
    showFacts(facts, info, name);
    programs?.line();
    const view = document.createElement("tickwave-view");
    view.setAttribute("src", src);
    if (annotations) view.setAttribute("annotations", annotations);
    if (persistence) view.setAttribute("persistence", persistence);
    view.setAttribute("open", "");
    view.setAttribute("wheel", "zoom");
    // For Export… in its ⋯ menu: the page shows no summary, so no link.
    view.setAttribute("download", "");
    const sidecar: string[] = [];
    let saying = false;
    view.addEventListener("tickwave-error", (e) => {
      const error = (e as CustomEvent<{ error: unknown; message: string }>).detail.error;
      if (error instanceof Error && error.name === "TickwaveSidecarError") {
        for (const line of error.message.split("\n")) sidecar.push(line);
        // They come one after another, in one task: said together, after the last.
        if (saying) return;
        saying = true;
        queueMicrotask(() => {
          saying = false;
          if (token === opened) say("The sidecar has problems, so the recording shows without what breaks a rule:", sidecar);
        });
      } else say(explain(error, src, name));
    });
    // The bar says what the view's own summary would, which the page leaves out.
    const named = () => {
      const of = (view as TickwaveView).summary;
      if (token !== opened || !of) return;
      byId("shown-name").textContent = of.title;
      byId("shown-facts").textContent = of.facts;
      // Whole for a pointer, where the bar is too narrow for them.
      byId("shown-facts").title = of.facts;
    };
    byId("shown-name").textContent = name;
    byId("shown-facts").textContent = byId("took").textContent = "";
    view.addEventListener("tickwave-summary", named);
    stood = null;
    view.addEventListener("tickwave-ready", () => (stood = (view as TickwaveView).window), { once: true });
    view.addEventListener("tickwave-window", () => shareBy.open && shareLink());
    here.append(view);
    // The sidecar's tables, as it is read and each time they change, where it holds any: one
    // dropdown, None its first choice.
    view.addEventListener("tickwave-persistences", (e) => {
      if (token !== opened) return;
      const listed = (e as CustomEvent<{ persistences: { id: string; label: string }[] }>).detail.persistences;
      table.replaceChildren(new Option("None", ""), ...listed.map((t) => new Option(t.label, t.id)));
      // A table the sidecar doesn't have, or no longer has, leaves the timeline shown, as the view
      // says, and the link names none.
      const asked = view.getAttribute("persistence");
      if (asked !== null && !listed.some((t) => t.id === asked)) {
        view.removeAttribute("persistence");
        relink();
      }
      table.value = view.getAttribute("persistence") ?? "";
      tables.hidden = listed.length === 0;
    });
    const recording = link ? fileNameOf(new URL(src, location.href)) || "recording.tickwave" : name;
    // Save puts the notes in a recording the page converts or merges, and in one from this computer
    // as it came, the editor's Save.
    const own = !link && !converted && onStage !== null;
    editor = attachEditor(view as TickwaveView, info, { src, recording, annotations, file: hand, save: saveTo, pageSaves: !!converted, bundle: own ? () => void saveWithSidecar(onStage!.file) : undefined, ...extra });
    const spec = parseWindow(span);
    const ticks = spec?.kind === "span" ? { start: toTicks(spec.start, info.timebase), end: toTicks(spec.end, info.timebase) } : null;
    if (at) void (view as TickwaveView).show(at, ticks);
    // One that doesn't read goes to the view beside an annotation too, which says so.
    if (span && (!at || spec === null)) view.setAttribute("window", span);
    saving.hidden = found.hidden = !converted;
    stage.hidden = false;
    // A recording from this computer can take another to merge with; one by its address can't.
    adding.hidden = link;
    attached.hidden = true;
    if (converted) converted(view as TickwaveView);
    if (!converted)
      // Once the view has drawn it comes into sight with the focus, so its keys work at once.
      view.addEventListener(
        "tickwave-ready",
        () => {
          // In one step, and not under a press: a button that moves away before the release loses it.
          if (token !== opened || document.documentElement.matches(":active")) return;
          view.scrollIntoView({ block: "nearest", behavior: "instant" });
          view.focus({ preventScroll: true });
        },
        { once: true },
      );
    linked = link ? { src, annotations, annotation: at, window: span, save: saveTo } : null;
    if (link) relink();
    else {
      history.replaceState(null, "", location.pathname);
      share.textContent = "Files from this computer can't be shared by link.";
    }
  }

  /** The table's settings, moves and trims as the capture came, or as Save last took them. */
  let settled = "";
  const setNow = () => JSON.stringify(inputs.length >= 2 ? mergeSettings() : shapedSettings());
  /** Whether a capture or a merge has names, moves or other settings no saved recording holds. */
  const unsavedSettings = () => making() && setNow() !== settled;
  /** Whether to go on where `what` puts away annotations or decoders that aren't saved, and with no
   * `what`, for another recording, a capture's settings too. */
  const leaveEdits = (what?: string) => {
    const lost = editor?.unsaved ? "The annotations have" : what === undefined && unsavedSettings() ? "This capture has" : null;
    return lost === null || confirm(`${lost} changes that aren't saved. ${what ?? "Open another recording"} and lose them?`);
  };
  window.addEventListener("beforeunload", (e) => {
    if (unsavedSettings()) e.preventDefault();
  });
  function shapeAgain(): void {
    if (!leaveEdits("Shape again")) return;
    if (inputs.length >= 2) void showMerge();
    else shapeCapture();
  }

  form.addEventListener("submit", (e) => {
    e.preventDefault();
    if (!leaveEdits()) return;
    letGo();
    const src = srcField.value.trim();
    const annotations = sidecarField.value.trim() || null;
    pick.hidden = true;
    inputs = [];
    merged = null;
    onStage = null;
    result = null;
    if (src) void open(src, annotations, src, true);
  });

  /** A GitHub attachment's two steps, download and choose, since the page can't read it. The
   * address bar then holds the link that shows them. */
  function showAttached(src: string, name: string): void {
    reset();
    pick.hidden = true;
    fill(true);
    byId("attached-name").textContent = name;
    attachedLink.href = src;
    attached.hidden = false;
    history.replaceState(null, "", `?${new URLSearchParams({ src })}`);
    byId("attached-share").replaceChildren("A link that opens these steps: ", Object.assign(document.createElement("a"), { href: location.href, textContent: location.href }));
    attachedLink.focus();
  }

  /** Why recording `r` doesn't open, or null. */
  async function unopened(r: File): Promise<string | null> {
    const src = registerFile(r, []);
    try {
      await recordingInfo(src);
      return null;
    } catch (e) {
      return explain(e, src, r.name);
    }
  }

  /** Why a set of files shows nothing, in words, with a line for each part of it. */
  interface Refusal {
    say: string;
    lines?: string[];
  }

  /** What was chosen or dropped: a recording opens, a capture converts first, and a zip opens as
   * its files would. It is read before anything is put away: files that open as nothing say why, and
   * what the page shows stays, with nothing asked first. */
  async function take(list: File[], folder: string | null): Promise<void> {
    letGo();
    const token = asked;
    const got = await readied(list, folder);
    if (token !== asked) return;
    if (typeof got !== "function") {
      say(got.say, got.lines);
      return;
    }
    if (!leaveEdits()) return;
    pick.hidden = true;
    inputs = [];
    merged = null;
    got();
  }

  /** What a set of files opens as, by `taken`, read as far as shows whether it opens: what shows it,
   * or why nothing does. A Saleae export's files take their zip's name if no folder gives one. */
  async function readied(list: File[], folder: string | null): Promise<(() => void) | Refusal> {
    const t = taken(list.map((f) => f.name));
    switch (t.take) {
      case "refuse":
        return t;
      case "open": {
        const r = list[t.recording];
        const why = await unopened(r);
        return why === null ? () => openOne(r, t.sidecar.map((i) => list[i])) : { say: why };
      }
      case "pick":
        return () => choices(t.members, t.jsonl, list);
      case "convert":
        return described(list, folder);
      case "unzip": {
        const got = await unzipped(t, list, folder);
        return "say" in got ? got : readied(got.files, got.folder);
      }
    }
  }

  /** The files of the zips among `list`, out of their folders, after the rest of it. A Saleae
   * export's files take the first zip's name if no folder gives one. */
  async function unzipped(of: { zips: readonly number[]; rest: readonly number[] }, list: File[], folder: string | null): Promise<{ files: File[]; folder: string } | Refusal> {
    const zips = of.zips.map((i) => list[i]);
    const files = of.rest.map((i) => list[i]);
    for (const zip of zips) {
      const m = await read({ op: "unzip", file: zip, ends: OPENED }, zip.name);
      if (m.op !== "unzipped") return { say: `${zip.name} couldn't be unzipped: ${failure(m)}.` };
      if (m.files.length === 0) {
        return { say: `${zip.name} holds nothing to open or convert: no .tickwave recording, and no capture (a Saleae export's .bin files, a sigrok .sr file, or a .vcd or .csv file).` };
      }
      files.push(...m.files);
    }
    return { files, folder: folder ?? zips[0].name.replace(ZIP, "") };
  }

  /** What went wrong, of an answer that isn't the one asked for. */
  const failure = (m: FromWorker) => (m.op === "failed" ? m.message : "the converter gave no answer");

  /** The worker reading what was chosen last, beside any job under way, which goes on. */
  let reader: Worker | null = null;
  /** Lets go of what was chosen before and is still being read. */
  const letGo = () => {
    asked++;
    reader?.terminate();
    reader = null;
    if (!worker) idle();
  };
  /** The converter's answer to `message`, about the file or folder `name`, which the page says it is
   * reading once that takes a while. No answer once `letGo` has let go of it. */
  const read = (message: ToWorker, name: string) =>
    new Promise<FromWorker>((answer) => {
      const w = new Worker(new URL("./tickwave-convert-worker.js", import.meta.url), { type: "module", name: "tickwave reader" });
      reader = w;
      const slow = setTimeout(() => {
        if (reader !== w || worker) return;
        clear();
        byId("pass").textContent = `Reading ${name}`;
        byId("count").textContent = "";
        bar.removeAttribute("value");
        running.hidden = false;
      }, 400);
      const done = (m: FromWorker) => {
        clearTimeout(slow);
        if (reader !== w) return;
        w.terminate();
        reader = null;
        if (!worker) idle();
        answer(m);
      };
      w.onmessage = (e: MessageEvent<FromWorker>) => done(e.data);
      w.onerror = (e) => {
        e.preventDefault();
        done({ op: "failed", message: e.message || "its worker failed to start" });
      };
      w.postMessage(message);
    });

  function openOne(r: File, sidecar: File[]): void {
    // Another recording: what Save saved last is not this one.
    result = null;
    onStage = { name: r.name, file: r, sidecar, from: null };
    void open(registerFile(r, sidecar), null, r.name, false, undefined, null, null, sidecar[0] ?? null);
  }

  /** Several recordings of `list`, listed to open one at a time, each with its own sidecar. */
  function choices(members: readonly Member[], jsonl: readonly number[], list: File[]): void {
    reset();
    /** The choice shown, which stays chosen where another doesn't open or the reader keeps unsaved annotations. */
    let shown: HTMLInputElement | null = null;
    byId("pick-title").textContent = pickTitle(members.length);
    pickList.replaceChildren(
      ...members.map(({ recording, hand }) => {
        const r = list[recording];
        const sidecar = hand === null ? [] : [hand, ...jsonl].map((i) => list[i]);
        const input = Object.assign(document.createElement("input"), { type: "radio", name: "pick" });
        input.addEventListener("change", async () => {
          const token = ++asked;
          const why = await unopened(r);
          if (token !== asked) return;
          if (why !== null) say(why);
          if (why !== null || !leaveEdits()) {
            if (shown) shown.checked = true;
            return;
          }
          shown = input;
          openOne(r, sidecar);
        });
        const label = document.createElement("label");
        label.append(input, ` ${r.name}`);
        if (hand !== null) label.append(Object.assign(document.createElement("span"), { className: "quiet", textContent: ", with its annotations" }));
        return label;
      }),
    );
    // The list is what the page shows now: what was above it goes, so nothing moves it once a
    // recording opens below.
    attached.hidden = true;
    fill(true);
    pick.hidden = false;
    pickList.querySelector("input")?.focus();
  }

  /** Starts one job in a worker of its own. `unmade` runs if it ends with nothing made, whatever
   * ends it: a failure, Cancel, another job or another recording. */
  const job = (message: ToWorker, on: (m: FromWorker) => void, unmade: (() => void) | null = null) => {
    end();
    undo = unmade;
    const w = new Worker(new URL("./tickwave-convert-worker.js", import.meta.url), { type: "module", name: "tickwave converter" });
    worker = w;
    w.onmessage = (e: MessageEvent<FromWorker>) => {
      if (worker === w) on(e.data);
    };
    w.onerror = (e) => {
      if (worker !== w) return;
      e.preventDefault();
      end();
      idle();
      say(`The converter stopped: ${e.message || "its worker failed to start"}.`);
    };
    w.postMessage(message);
  };

  /** A capture, as far as what it holds: what converts it, or why nothing does. */
  async function described(list: File[], folder: string | null): Promise<(() => void) | Refusal> {
    const chosen = captureFiles(list.map((f) => f.name), folder);
    if ("refuse" in chosen) return { say: chosen.refuse };
    const from = chosen.files.map((i) => list[i]);
    const name = captureName(chosen.kind, chosen.stem, from[0].name);
    const m = await read({ op: "describe", kind: chosen.kind, files: from }, name);
    if (m.op !== "described") return { say: unread(chosen.kind, from[0].name, failure(m)) };
    const beside = besideCapture(list.map((f) => f.name)).map(([name, reason]) => ({ name, reason }));
    const holds: Described = { ...m.described, skipped: [...m.described.skipped, ...beside] };
    if (holds.channels.length === 0) return { say: noChannels(name), lines: holds.skipped.map((s) => `${s.name}: ${s.reason}`) };
    return () => {
      reset();
      capture = null;
      captureNotes = null;
      ({ kind, stem } = chosen);
      files = from;
      lastDescribed = holds;
      // Every channel at once, as the capture names them: the view shows the result, and the table
      // beside it shapes the next conversion.
      show(holds);
      run(settings() as Settings);
    };
  }

  function sayBeside(skipped: (readonly [string, string])[], notes: string[]): void {
    skippedBox.textContent = besideFacts(skipped, notes);
    skippedBox.hidden = skippedBox.textContent === "";
  }

  /** The capture's channels in the table. */
  function show(described: Described): void {
    channels = described.channels;
    setupHides = new Set();
    saySetup("");
    const name = captureName(kind, stem, files[0].name);
    byId("source").textContent = name;
    // An analog channel the capture gives no unit: its values have none until one is typed in.
    const unitless = channels.filter((c) => c.analog && !c.unit).map((c) => c.name);
    byId("source-facts").textContent = captureFacts(kind, channels.length, unitless);
    const skipped = described.skipped.map((s) => [s.name, s.reason] as const);
    rows.replaceChildren(...channels.flatMap((c) => withTimes(channelRow(c.name, c.name, c.analog, c.unit, channelAbout(c.analog, c.count)))));
    sayBeside(skipped, described.notes);
    rateRow.hidden = !described.rateMissing;
    rateField.value = "";
    settled = JSON.stringify(settings());
  }

  const field = (cls: string, label: string, value = "", size?: number) => {
    const f = Object.assign(document.createElement("input"), { type: "text", value, spellcheck: false, className: cls });
    if (size) f.size = size;
    f.setAttribute("aria-label", label);
    return f;
  };
  const cell = (...els: (Node | string)[]) => {
    const td = document.createElement("td");
    td.append(...els);
    return td;
  };
  /** A field's cell, with its column's name, which a phone shows over the field as the row
   * stacks. */
  const labelledCell = (label: string, el: HTMLElement) => {
    const td = cell(el);
    td.dataset.label = label;
    return td;
  };

  /** Each channel's row of exact times, by its row. */
  const timesOf = new WeakMap<Element, HTMLTableRowElement>();
  /** A channel's row, with its row of exact times after it. */
  const withTimes = (tr: HTMLTableRowElement) => [tr, timesOf.get(tr) ?? []].flat();
  /** What a row's channel is worked out from, by the capture's names, for one added here. */
  const derivedOf = new WeakMap<Element, Derive>();

  /** A channel's row, `key` the view's name for it and `own` its source's: whether to take it, its
   * name and unit, and its move and kept span. */
  function channelRow(key: string, own: string, analog: boolean, unit: string | null, about: string): HTMLTableRowElement {
    const tr = document.createElement("tr");
    tr.dataset.source = key;
    const take = Object.assign(document.createElement("input"), { type: "checkbox", checked: true, className: "take" });
    take.setAttribute("aria-label", `Take ${key}`);
    take.addEventListener("change", showTaken);
    const where = cell(own, " ", Object.assign(document.createElement("span"), { className: "quiet", textContent: about }));
    const shape = [field("offset", `Move ${key} by`, "", 9), field("from", `Keep ${key} from`, "", 11), field("to", `Keep ${key} to`, "", 11)];
    for (const f of shape) f.addEventListener("change", () => shapeRow(tr));
    // The exact times, behind a disclosure, in a row of their own under the channel's across the
    // table, so the columns keep their widths as it opens: the grips and trims in the view do the
    // same by drag.
    const under = Object.assign(document.createElement("tr"), { className: "times", hidden: true });
    const times = document.createElement("div");
    under.append(Object.assign(document.createElement("td"), { colSpan: 5 }));
    under.cells[0].append(times);
    timesOf.set(tr, under);
    times.append(
      ...shape.map((f, i) => {
        const label = document.createElement("label");
        label.append(["Moved by", "Keep from", "Keep to"][i], f);
        return label;
      }),
    );
    const open = Object.assign(document.createElement("button"), { type: "button", className: "button time" });
    open.append(Object.assign(document.createElement("span"), { className: "swap", innerHTML: "<span>Time ▸</span><span class=\"off\">Time ▾</span>" }));
    open.setAttribute("aria-label", `Time of ${key}`);
    open.setAttribute("aria-expanded", "false");
    open.addEventListener("click", () => {
      under.hidden = !under.hidden;
      open.setAttribute("aria-expanded", String(!under.hidden));
      const [shut, shown] = open.querySelectorAll(".swap > span");
      shut.classList.toggle("off", !under.hidden);
      shown.classList.toggle("off", under.hidden);
    });
    const name = field("name", `Name for ${key}`, key);
    name.addEventListener("input", showNames);
    tr.append(
      cell(take),
      where,
      labelledCell("Name", name),
      analog ? labelledCell("Unit", field("unit", `Unit for ${key}`, unit ?? "", 4)) : cell(),
      cell(open),
    );
    return tr;
  }

  /** The row of a channel worked out here, `unit` its unit: its name, and Remove in place of the
   * times, which are its channels'. */
  function derivedRow(d: Derive, unit: string): HTMLTableRowElement {
    const tr = document.createElement("tr");
    tr.dataset.source = d.name;
    derivedOf.set(tr, d);
    const take = Object.assign(document.createElement("input"), { type: "checkbox", checked: true, className: "take" });
    take.setAttribute("aria-label", `Take ${d.name}`);
    take.addEventListener("change", showTaken);
    const name = field("name", `Name for ${d.name}`, d.name);
    name.addEventListener("input", showNames);
    const remove = Object.assign(document.createElement("button"), { type: "button", className: "button time", textContent: "Remove" });
    remove.setAttribute("aria-label", `Remove ${d.name}`);
    remove.addEventListener("click", () => {
      const user = rowsOf().find((r) => r !== tr && derivedOf.has(r) && operands(derivedOf.get(r)!).includes(d.name));
      if (user) {
        say(`${nameOf(user.dataset.source!)} is worked out from ${nameOf(d.name)}: remove it first.`);
        return;
      }
      clear();
      tr.remove();
      showTaken();
    });
    tr.append(cell(take), cell(d.name, " ", Object.assign(document.createElement("span"), { className: "quiet from" })), labelledCell("Name", name), labelledCell("Unit", Object.assign(document.createElement("span"), { textContent: unit })), cell(remove));
    return tr;
  }

  /** Puts a channel worked out here in the table, under the first it's worked out from. */
  function placeDerived(tr: HTMLTableRowElement): void {
    const from = rowsOf().find((r) => r.dataset.source === operands(derivedOf.get(tr)!)[0]);
    if (from) withTimes(from).at(-1)!.after(tr);
    else rows.append(tr);
    aboutDerived();
  }

  /** The name typed for the row of `source`, or its own where none is. */
  const nameOf = (source: string) => {
    const tr = rowsOf().find((r) => r.dataset.source === source);
    return (tr && input(tr, "name")?.value.trim()) || source;
  };

  /** What each channel worked out here says it's from, by the names typed. */
  function aboutDerived(): void {
    for (const tr of rowsOf()) {
      const d = derivedOf.get(tr);
      if (d) tr.querySelector(".from")!.textContent = derivedAbout(renamed(d, d.name, nameOf));
    }
  }

  const input = (tr: Element, cls: string) => tr.querySelector<HTMLInputElement>(`input.${cls}`) ?? timesOf.get(tr)?.querySelector<HTMLInputElement>(`input.${cls}`) ?? null;
  /** The table's channel rows, without a merge's head rows. */
  const rowsOf = () => [...rows.querySelectorAll<HTMLTableRowElement>("tr[data-source]")];

  /** Each name as typed in the table, on the view, until a conversion gives the recording it. */
  function showNames(): void {
    aboutDerived();
    const v = shapedView;
    if (!v) return;
    const names: Record<string, string> = {};
    for (const tr of rowsOf()) {
      const recorded = shownNames.get(tr.dataset.source!);
      const typed = input(tr, "name")?.value.trim() ?? "";
      if (recorded !== undefined && typed !== "") names[recorded] = typed;
    }
    for (const [i, c] of (merged?.mergedInfo.channels ?? []).entries()) {
      const typed = addedAs(i);
      if (typed) names[c.name] = typed;
    }
    v.names = names;
  }

  /** Take all, or take none where all are taken: a press switches between them. */
  const allTaken = () => rowsOf().every((tr) => input(tr, "take")!.checked);
  takeAll.addEventListener("click", () => {
    const to = !allTaken();
    for (const tr of rowsOf()) input(tr, "take")!.checked = to;
    showTaken();
  });

  /** The name the merge's channel `i` had in the table of the capture it was worked out on: null
   * where it wasn't taken there, undefined for any other channel and where it keeps its own. */
  function addedAs(i: number): string | null | undefined {
    const o = merged!.origin(i);
    const from = inputs[o.input];
    const own = from.info.channels[o.channel].name;
    return from.from?.added.find(([name]) => name === own)?.[1];
  }

  /** The view shows the taken channels, in the table's order. */
  function showTaken(): void {
    const [none, all] = takeAll.querySelectorAll(".swap > span");
    const every = allTaken();
    none.classList.toggle("off", !every);
    all.classList.toggle("off", every);
    showTook();
    const v = shapedView;
    if (!v) return;
    const names = rowsOf()
      .filter((tr) => input(tr, "take")!.checked)
      .map((tr) => shownNames.get(tr.dataset.source!))
      .filter((n): n is string => n !== undefined);
    // A derived channel shows while its operands are taken, after its first.
    for (const [i, c] of (merged?.mergedInfo.channels ?? []).entries()) {
      if (c.kind !== "analog" || !c.derived || addedAs(i) === null || !c.derived.operands.every((n) => names.includes(n))) continue;
      names.splice(names.indexOf(c.derived.operands[0]) + 1, 0, c.name);
    }
    if (names.length > 0) v.setAttribute("channels", channelsText(names));
  }

  /** A row's move and trim, from its fields, on the view. */
  function shapeRow(tr: HTMLTableRowElement): void {
    const v = shapedView;
    // A channel worked out from others moves with them.
    if (derivedOf.has(tr)) return;
    // A shape goes by the capture's name for the channel, as the row does.
    const source = tr.dataset.source!;
    const tb = v ? recordingTimebase : null;
    if (!v || !shownNames.has(source) || !tb) return;
    const [offset, from, to] = ["offset", "from", "to"].map((cls) => ticksOf(input(tr, cls)!.value, tb));
    const bad = [offset, from, to].some((t) => Number.isNaN(t));
    for (const cls of ["offset", "from", "to"]) input(tr, cls)!.setAttribute("aria-invalid", String(bad && Number.isNaN(ticksOf(input(tr, cls)!.value, tb))));
    if (bad) {
      say(badTime(tr.dataset.source!));
      return;
    }
    clear();
    v.shape = { [source]: { offset: offset ?? 0, keep: from === null && to === null ? null : { from: from ?? -Infinity, to: to ?? Infinity } } };
    fillShape(v.shape);
    editor?.shaped();
  }

  /** The table's fields from the view's shapes, and its rows in the view's order. */
  function fillShape(shape: Record<string, ChannelShape>, order?: readonly string[]): void {
    const tb = recordingTimebase;
    if (!tb) return;
    const source = new Map([...shownNames].map(([s, n]) => [n, s]));
    for (const tr of rowsOf()) {
      const s = shape[tr.dataset.source!];
      if (!s || derivedOf.has(tr)) continue;
      input(tr, "offset")!.value = s.offset === 0 ? "" : timeOf(s.offset, tb);
      input(tr, "from")!.value = s.keep ? timeOf(s.keep.from, tb) : "";
      input(tr, "to")!.value = s.keep ? timeOf(s.keep.to, tb) : "";
    }
    if (order) {
      const byName = new Map(rowsOf().map((tr) => [tr.dataset.source!, tr]));
      const ordered = order.map((n) => byName.get(source.get(n) ?? "")).filter((tr): tr is HTMLTableRowElement => tr !== undefined);
      const all = [...ordered, ...rowsOf().filter((tr) => !ordered.includes(tr))];
      // A merge's rows stay under their recording's head.
      const heads = [...rows.querySelectorAll<HTMLTableRowElement>("tr.input")];
      if (heads.length === 0) rows.append(...all.flatMap(withTimes));
      else for (const h of heads) rows.append(h, ...all.filter((tr) => tr.dataset.input === h.dataset.input).flatMap(withTimes));
    }
    showTook();
  }

  /** The metadata field's lines, or what is wrong with one. */
  const metaField = () => metaOf(byId<HTMLTextAreaElement>("meta").value);

  /** The block size from its field, or what is wrong with it, the field marked so. */
  function blockKibOf(): number | string {
    const field = byId<HTMLInputElement>("block");
    const kib = field.valueAsNumber;
    const bad = !(Number.isInteger(kib) && kib >= 1 && kib <= MAX_BLOCK_KIB);
    field.setAttribute("aria-invalid", String(bad));
    return bad ? `Block size is a whole number of KiB from 1 to ${MAX_BLOCK_KIB}.` : kib;
  }

  /** The form as the converter's settings, or what is wrong with it. */
  function settings(): Settings | string {
    // First, so the field's mark is current whichever check below answers.
    const blockKib = blockKibOf();
    const taken: [string, string][] = [];
    const units: [string, string][] = [];
    const derived: Derive[] = [];
    // In the table's order, which follows the rows' order in the view.
    for (const tr of rowsOf()) {
      if (!input(tr, "take")!.checked) continue;
      const d = derivedOf.get(tr);
      if (d) {
        derived.push(renamed(d, input(tr, "name")!.value.trim(), nameOf));
        continue;
      }
      const c = channels.find((c) => c.name === tr.dataset.source)!;
      const to = input(tr, "name")!.value.trim();
      taken.push([c.name, to]);
      const unit = input(tr, "unit");
      const u = unit?.value.trim() ?? "";
      if (unit && u && u !== (c.unit ?? "")) units.push([to, u]);
    }
    const problem = takenProblem(taken.length === 0 ? [] : [...taken, ...derived.map((d): [string, string] => [d.name, d.name])]);
    if (problem) return problem;
    const meta = metaField();
    if (typeof meta === "string") return meta;
    if (typeof blockKib === "string") return blockKib;
    return {
      ...DEFAULTS,
      channels: taken,
      title: byId<HTMLInputElement>("title").value.trim() || null,
      meta,
      level: byId<HTMLInputElement>("level").valueAsNumber,
      blockKib,
      units,
      rate: rateRow.hidden ? null : rateField.value.trim() || null,
      derived,
    };
  }

  /** Converts the capture with `chosen`, and hands `done` what it made. */
  function run(chosen: Settings, done: (made: Conversion) => void = converted, unmade: (() => void) | null = null): void {
    work(
      { op: "convert", kind, files, settings: chosen },
      (m) => {
        if (m.op === "converted") done({ file: new File([m.file], `${stem}.tickwave`), codes: m.codes, seconds: m.seconds, settings: chosen });
      },
      unmade,
    );
  }

  /** Runs a conversion or a merge with its progress onStage, and hands `done` what it made, or runs
   * `unmade` where it makes nothing. */
  function work(message: ToWorker, done: (m: Extract<FromWorker, { op: "converted" | "merged" }>) => void, unmade: (() => void) | null = null): void {
    clear();
    settingsForm.inert = true;
    save.setAttribute("aria-disabled", "true");
    running.hidden = false;
    byId("pass").textContent = "Starting";
    byId("count").textContent = "";
    bar.removeAttribute("value");
    let total = 0;
    let taken = 0;
    job(message, (m) => {
      switch (m.op) {
        case "start":
          byId("pass").textContent = passLabel(m.pass, m.channel, message.op === "merge");
          total = m.total;
          taken = 0;
          bar.max = Math.max(total, 1);
          bar.value = 0;
          byId("count").textContent = "";
          break;
        case "step":
          taken += m.n;
          bar.value = taken;
          byId("count").textContent = passCount(taken, total);
          break;
        case "converted":
        case "merged":
          undo = null;
          end();
          idle();
          done(m);
          break;
        case "failed":
          end();
          idle();
          say(failed(m.message, message.op === "merge"));
          break;
      }
    }, unmade);
  }

  /** A conversion done: the capture's first is shaped next; a later one, made by Save, is saved. */
  function converted(made: Conversion): void {
    if (capture) return void showSaved(made.file, made.codes, made.seconds, null, carrying);
    capture = made;
    for (const tr of rowsOf()) for (const cls of ["offset", "from", "to"]) if (input(tr, cls)) input(tr, cls)!.value = "";
    shapeCapture();
  }

  /** The capture converted again with a channel added, shown as it was. */
  function convertedAgain(made: Conversion): void {
    const { recipe, window } = shapedView!;
    const notes = editor && editor.notes().length > 0 ? editor.text : null;
    const was = captureInfo?.contentId;
    capture = made;
    const token = opened;
    void recordingInfo(registerFile(made.file, [])).then((info) => {
      if (token !== opened) return;
      // The notes stay the same capture's, whose id the added channel changes.
      captureNotes = notes === null ? null : new File([was && info.contentId ? notes.replaceAll(was, info.contentId) : notes], `${stem}.annotations.toml`);
      shapeCapture((view) => {
        view.setWindow(window.start, window.end);
        if (recipe) view.recipe = recipe;
      });
    });
  }

  const deriving = deriveForm(
    byId("derive"),
    byId("derive-open").querySelector("button")!,
    () =>
      rowsOf()
        .filter((tr) => input(tr, "unit") || derivedOf.get(tr)?.rule === "sensor")
        .map((tr) => ({ key: tr.dataset.source!, name: nameOf(tr.dataset.source!), added: derivedOf.has(tr) })),
    addDerived,
  );

  /** Adds a channel worked out from the table's: the capture is converted again with it, and shown
   * as it was, the notes, decoders, moves and trims on it kept. Answers why it can't be worked out,
   * in the names typed. */
  async function addDerived(d: Derive): Promise<string | null> {
    const c = capture;
    if (!c || !shapedView) return MERGE_NOT_READY;
    const added = rowsOf().flatMap((tr) => derivedOf.get(tr) ?? []);
    const stored = rowsOf().filter((tr) => !derivedOf.has(tr));
    const answer = await new Promise<string[] | string>((done) =>
      job(
        {
          op: "derive",
          channels: stored.map((tr) => [nameOf(tr.dataset.source!), input(tr, "unit")?.value.trim() ?? null]),
          derived: [...added, d].map((e) => renamed(e, e === d ? d.name : nameOf(e.name), nameOf)),
        },
        (m) => {
          if (m.op === "derived") done(m.units);
          else if (m.op === "failed") done(m.message);
          end();
        },
        () => done("Stopped before it was added."),
      ),
    );
    if (typeof answer === "string") return answer;
    // Its name in the capture's conversion, where no channel has it.
    const taken = new Set(rowsOf().map((tr) => tr.dataset.source!));
    let key = d.name;
    for (let n = 2; taken.has(key); n++) key = `${d.name} (${n})`;
    const tr = derivedRow({ ...d, name: key }, answer.at(-1)!);
    input(tr, "name")!.value = d.name;
    placeDerived(tr);
    const units = stored.flatMap((r): [string, string][] => {
      const typed = input(r, "unit")?.value.trim();
      return typed && typed !== (channels.find((c) => c.name === r.dataset.source)?.unit ?? "") ? [[r.dataset.source!, typed]] : [];
    });
    run({ ...c.settings, units, derived: rowsOf().flatMap((r) => derivedOf.get(r) ?? []) }, convertedAgain, () => tr.remove());
    return null;
  }

  /** The size of what was converted or merged, and how long that took; empty for a merge not made. */
  let tookSaid = "";

  /** That, beside Save, or how much of it Save writes where a channel taken is trimmed. */
  function showTook(): void {
    const v = shapedView;
    const channels = (merged?.mergedInfo ?? captureInfo)?.channels ?? [];
    const kept = rowsOf().flatMap((tr) => {
      const c = input(tr, "take")!.checked && !derivedOf.has(tr) ? channels.find((c) => c.name === shownNames.get(tr.dataset.source!)) : undefined;
      return c ? [{ start: channelStart(c), end: c.end, moved: moveOf(c.name), keep: v?.shape[c.name]?.keep ?? null }] : [];
    });
    byId("took").textContent = (v && recordingTimebase && trimmed(kept, recordingTimebase)) || tookSaid;
  }

  /** What the conversion found, beside Save: how each analog channel is stored, in words. */
  function conversionFacts(file: File, codes: [string, number | null][], seconds: number, report: string[] | null = null): void {
    tookSaid = took(file.size, seconds, report !== null);
    showTook();
    found.textContent = report ? mergeReport(report) : stored(codes);
  }

  /** The capture in the view, shaped by the table: moved, trimmed and reordered as it says. `then`
   * has the view before it draws. */
  function shapeCapture(then?: (view: TickwaveView) => void): void {
    const c = capture!;
    result = null;
    merging(false);
    onStage = { name: kind === "saleae" ? stem : files[0].name, file: c.file, sidecar: [], from: { kind, files, described: lastDescribed!, converted: c, added: [] } };
    const notes = captureNotes;
    // Notes on the capture go into the recording saved, each on one channel moved with it.
    const held = { held: true, written: notes !== null, moved: (cs: readonly string[]) => (cs.length === 1 ? moveOf(cs[0]) : 0) };
    void open(registerFile(c.file, notes ? [notes] : []), null, c.file.name, false, (view) => {
      shownNames = new Map([...c.settings.channels, ...c.settings.derived.map((d): [string, string] => [d.name, d.name])]);
      shapedView = view;
      view.shaping = true;
      then?.(view);
      void recordingInfo(view.getAttribute("src")!).then((info) => {
        recordingTimebase = info.timebase;
        captureInfo = info;
        // The table's moves and trims, its order and its names, from a shaping before.
        for (const tr of rowsOf()) shapeRow(tr);
        showTaken();
        showNames();
      });
      view.addEventListener("tickwave-shape", (e) => {
        const d = (e as CustomEvent<{ shape: Record<string, ChannelShape>; channels: string[] }>).detail;
        fillShape(d.shape, d.channels);
        editor?.shaped();
      });
      save.textContent = `Save ${c.file.name}`;
      conversionFacts(c.file, c.codes, c.seconds);
      // The next thing to do is save it: the focus goes there, and brings it into sight.
      save.focus();
    }, null, null, notes, held);
  }

  /** Channel `name`'s move in the view shaping it: its offset and its group's alignment. */
  function moveOf(name: string): number {
    const v = shapedView;
    if (!v) return 0;
    const group = v.groups.find((g) => g.channels.includes(name));
    return (v.shape[name]?.offset ?? 0) + (group ? (v.aligns[group.name] ?? 0) : 0);
  }

  /** The capture's notes and decoders at Save, and each channel Save keeps: its new name, its move
   * and its kept span, in the capture's ticks. Null where there are neither notes nor decoders. */
  interface Carrying {
    notes: Note[];
    tables: readonly Analysis[];
    channels: Map<string, Kept>;
    info: RecordingInfo;
  }
  let carrying: Carrying | null = null;

  /** The window the view onStage shows, and the axis it's on: a merge's first recording's where its
   * alignment puts it. */
  interface Standing {
    window: [number, number];
    from: Saved["to"];
  }
  /** The view as it stood when Save was pressed, for the recording it writes to open so. */
  let standing: Standing | null = null;
  /** The channels that recording opens without, by their names in it. */
  let hiding: string[] = [];

  const axisOf = ({ timebase, sources, length }: RecordingInfo) => ({ timebase, origin: sources?.[0]?.origin ?? 0, beginS: sources?.[0]?.begin_s ?? 0, length });

  /** How the view stands now. Null where it shows all of what it opened: a channel moved past the
   * end of that doesn't make it a window. */
  async function stands(): Promise<Standing | null> {
    const view = here.querySelector<TickwaveView>("tickwave-view");
    if (!view) return null;
    const { start, end } = view.window;
    const aligned = view.aligns[view.groups[0]?.name] ?? 0;
    const from = axisOf(await recordingInfo(view.getAttribute("src")!));
    if (start <= 0 && end >= from.length) return null;
    return { window: [Math.round(start), Math.round(end)], from: { ...from, origin: from.origin + aligned } };
  }

  /** What the saved recording carries of the capture's notes and decoders, as Save starts. */
  function carryingAt(chosen: Settings): Carrying | null {
    const notes = editor?.notes() ?? [];
    const tables = editor?.tables() ?? [];
    const text = editor?.text ?? null;
    // Not read yet, as just after Shape again: the notes kept from the last Save stay.
    if (text !== null) captureNotes = notes.length > 0 || tables.length > 0 ? new File([text], `${stem}.annotations.toml`) : null;
    const info = captureInfo;
    if ((notes.length === 0 && tables.length === 0) || !info || !shapedView) return null;
    const shape = shapedView.shape;
    const channels = new Map<string, Kept>();
    for (const [source, name] of chosen.channels) {
      const c = info.channels.find((c) => c.name === source);
      if (!c) continue;
      const keep = shape[source]?.keep;
      channels.set(source, { name, moved: moveOf(source), from: keep?.from ?? channelStart(c), to: keep?.to ?? c.end });
    }
    // A channel worked out here lies where the first it's worked out from does.
    const added = new Map(rowsOf().flatMap((tr) => (input(tr, "take")!.checked && derivedOf.get(tr)) || []).map((d) => [d.name, d]));
    const stored = (key: string): string => (added.has(key) ? stored(operands(added.get(key)!)[0]) : key);
    for (const key of added.keys()) {
      const on = channels.get(stored(key));
      if (on) channels.set(key, { ...on, name: nameOf(key) });
    }
    return { notes, tables, channels, info };
  }

  /** Saves the recording `made` with the capture's notes and decoders `from` in it, and shows it as
   * a recording opened: annotations can be edited on it. Where they can't go in it, says why and
   * stays on the capture. A merge's `report` says what it left out or renamed. */
  async function showSaved(made: File, codes: [string, number | null][], seconds: number, report: string[] | null = null, from: Carrying | null = null): Promise<void> {
    const token = opened;
    carrying = null;
    let file = made;
    let holds: Awaited<ReturnType<typeof savedWith>>;
    try {
      holds = await savedWith(made, from);
    } catch (e) {
      if (token === opened) say(`${made.name} couldn't be saved with what's on it: ${e instanceof Error ? e.message : e}`);
      return;
    }
    if (token !== opened) return;
    const { hand, said, window } = holds;
    if (hand) {
      const whole = await bundled(made, { [hand.name]: hand.text });
      if (whole === null || token !== opened) return;
      file = whole;
    }
    download(file);
    settled = setNow();
    [result, resultHand, resultWindow] = [file, hand?.text ?? null, window];
    onStage = { name: file.name, file, sidecar: [], from: null };
    await open(registerFile(file, []), null, file.name, false, () => {
      settingsForm.hidden = true;
      save.textContent = `Save ${file.name}`;
      conversionFacts(file, codes, seconds, report);
      if (said) found.textContent = [found.textContent, said].filter(Boolean).join(" ");
      stageMenu.button.focus();
    });
  }

  /** The hand-written file for the sidecar of `made`, the recording Save wrote: with the capture's
   * notes and decoders `from`, and opening it as the view stood; none where it holds neither. What
   * Save says of them, and the window it opens on. */
  async function savedWith(made: File, from: Carrying | null): Promise<{ hand: { name: string; text: string } | null; said: string | null; window: [number, number] | null }> {
    const [at, hides] = [standing, hiding];
    const src = registerFile(made, []);
    const info = await recordingInfo(src);
    const id = info.contentId;
    if (!id) throw new Error("the recording states no content id for a sidecar to pin");
    const to = axisOf(info);
    const c = from && carry(from.notes, from.tables, { channels: from.channels, from: axisOf(from.info), to });
    const names = info.channels.map((ch) => ch.name);
    const shown = names.filter((n) => !hides.includes(n));
    const opens = opening(shown, at?.window ?? null, at?.from ?? null, to, names);
    const window = at && windowIn(at.window, at.from, to);
    const said = [c && carriedText(c), opens.said].filter(Boolean).join(" ") || null;
    const noted = c !== null && (c.fields.length > 0 || c.decode.length > 0);
    if (!noted && !opens.view) return { hand: null, said, window };
    // A merge bundles its recordings' generated notes already, which its own file includes.
    const own = !noted && info.bundled === true ? await bundledSidecar(src) : null;
    const { name, text } = own ?? { name: `${made.name.replace(/\.tickwave$/i, "")}.annotations.toml`, text: await newSidecar(made.name, id, c?.fields ?? [], c?.decode ?? []) };
    return { hand: { name, text: opens.view ? await edited(text, { op: "view", ...opens.view }) : text }, said, window };
  }

  /** `text`, the hand-written file of the sidecar of the recording at `src`, opening it as the view
   * stands: as it is where it opens so already, however it says that. */
  async function openingSo(src: string, text: string, now: Standing | null): Promise<string> {
    const info = await recordingInfo(src);
    const was = await readSidecar(src, text, null).then(
      (s) => s.view,
      () => null,
    );
    const to = axisOf(info);
    const stored = was && windowIn([was.start ?? 0, was.end ?? info.length], to, to);
    const window = now && windowIn(now.window, now.from, to);
    if (window?.[0] === stored?.[0] && window?.[1] === stored?.[1]) return text;
    const at: Partial<Opening> = window ? { start: timeText(window[0], to.timebase), end: timeText(window[1], to.timebase) } : {};
    return edited(text, { op: "view", ...at });
  }

  /** What the capture took of a recording's setup, under its facts; empty for nothing. */
  function saySetup(said: string): void {
    const p = byId("setup-said");
    p.textContent = said;
    p.hidden = said === "";
  }

  /** The setup of the recording among `files`, with its sidecar's files where they are there too, else
   * the sidecar it bundles. */
  async function readSetup(files: readonly File[]): Promise<Setup> {
    const recording = files.find((f) => RECORDING.test(f.name));
    if (!recording) throw new Error("Choose a .tickwave recording to take the setup of.");
    const src = registerFile(recording, files.filter((f) => f !== recording));
    let info: RecordingInfo;
    try {
      info = await recordingInfo(src);
    } catch (e) {
      throw new Error(explain(e, src, recording.name));
    }
    const beside = files.find((f) => /\.toml$/i.test(f.name));
    const hand = beside ? await beside.text() : info.bundled === true ? ((await bundledSidecar(src))?.text ?? null) : null;
    const sidecar = hand === null ? null : await readSidecar(src, hand, null);
    return {
      file: recording.name,
      channels: info.channels.flatMap((c) => (c.kind === "unavailable" || (c.kind === "analog" && c.derived) ? [] : [{ name: c.name, sourceName: c.sourceName ?? c.name, unit: c.kind === "analog" ? c.unit : null }])),
      shown: sidecar?.view?.channels ?? null,
      decoders: sidecar?.analyses ?? [],
    };
  }

  /** The capture shaped takes the names, units, order, hidden channels and decoders of the recording
   * among `files`: into its table, its view and its notes. */
  async function useSetup(files: readonly File[]): Promise<void> {
    clear();
    const token = opened;
    let setup: Setup;
    try {
      setup = await readSetup(files);
    } catch (e) {
      if (token === opened) say(e instanceof Error ? e.message : String(e));
      return;
    }
    if (token !== opened || !making() || capture === null) return;
    const rowOf = new Map(rowsOf().map((tr) => [tr.dataset.source!, tr]));
    const taken = takeSetup(
      setup,
      channels.map((c) => ({ source: c.name, name: input(rowOf.get(c.name)!, "name")!.value.trim(), analog: c.analog })),
    );
    if ("refused" in taken) {
      say(taken.refused);
      return;
    }
    for (const { source, given } of taken.rows) {
      const tr = rowOf.get(source)!;
      rows.append(...withTimes(tr));
      if (!given) continue;
      input(tr, "name")!.value = given.name;
      const unit = input(tr, "unit");
      if (unit && given.unit) unit.value = given.unit;
    }
    setupHides = new Set(taken.rows.flatMap((r) => (r.given?.hidden ? [r.source] : [])));
    showTaken();
    showNames();
    saySetup(taken.said);
    if (taken.decoders.length > 0) await editor?.decode(taken.decoders);
  }

  const setupFiles = Object.assign(document.createElement("input"), { type: "file", multiple: true, accept: ".tickwave,.toml,.jsonl", hidden: true, id: "setup-files" });
  byId("stage-more").after(setupFiles);
  setupFiles.addEventListener("change", () => {
    const files = [...(setupFiles.files ?? [])];
    setupFiles.value = "";
    if (files.length > 0) void useSetup(files);
  });

  /** Offers `file` to save. */
  function download(file: File): void {
    const a = Object.assign(document.createElement("a"), { href: URL.createObjectURL(file), download: file.name });
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 0);
  }

  /** The table's settings with the view's moves and trims, as the converter's times, by name. */
  function shapedSettings(): Settings | string {
    const chosen = settings();
    if (typeof chosen === "string") return chosen;
    const tb = recordingTimebase;
    const shape = shapedView?.shape ?? {};
    const named = new Map(chosen.channels);
    const offsets: [string, string][] = [];
    const keeps: [string, string | null, string | null][] = [];
    for (const [source, s] of Object.entries(shape)) {
      const name = named.get(source);
      if (!name || !tb) continue;
      if (s.offset !== 0) offsets.push([name, settingTime(s.offset, tb)]);
      if (s.keep) keeps.push([name, settingTime(s.keep.from, tb), settingTime(s.keep.to, tb)]);
    }
    const keepsBeginS = keeps.length > 0 ? (captureInfo?.sources?.[0]?.begin_s ?? null) : null;
    return { ...chosen, offsets, keeps, keepsBeginS };
  }


  // Merging -------------------------------------------------------------------------------------

  /** The table and the form for one capture, or for a merge. */
  function merging(on: boolean): void {
    byId("merge-note").hidden = !on;
    byId("shape-note").hidden = on;
    byId("derive-open").hidden = on || !channels.some((c) => c.analog);
    deriving.shut();
    byId("from-col").textContent = on ? "In its recording" : "In the capture";
    if (on) {
      rateRow.hidden = true;
    }
  }

  /** What the table's rows say, by the channel each shapes, and each recording's alignment. Times
   * go as times with a unit: a tick count means another time on another time axis. */
  function tableFields(): { rows: Map<string, Record<string, string | boolean>>; aligns: Map<string, string> } {
    const tb = recordingTimebase;
    const time = (el: HTMLInputElement) => {
      const t = tb ? ticksOf(el.value, tb) : null;
      return t === null || Number.isNaN(t) || !tb ? el.value : timeOf(t, tb);
    };
    const saved = new Map<string, Record<string, string | boolean>>();
    for (const tr of rowsOf()) {
      const f: Record<string, string | boolean> = { take: input(tr, "take")!.checked };
      for (const cls of ["name", "unit", "offset", "from", "to"]) {
        const el = input(tr, cls);
        if (el) f[cls] = cls === "name" || cls === "unit" ? el.value : time(el);
      }
      saved.set(tr.dataset.source!, f);
    }
    const aligns = new Map([...rows.querySelectorAll<HTMLTableRowElement>("tr.input")].map((h) => [h.dataset.name!, time(input(h, "align")!)]));
    return { rows: saved, aligns };
  }

  function restoreFields(saved: ReturnType<typeof tableFields>): void {
    for (const tr of rowsOf()) {
      const f = saved.rows.get(tr.dataset.source!);
      if (!f) continue;
      input(tr, "take")!.checked = f.take as boolean;
      for (const cls of ["name", "unit", "offset", "from", "to"]) {
        const el = input(tr, cls);
        if (el && typeof f[cls] === "string") el.value = f[cls];
      }
    }
    for (const h of rows.querySelectorAll<HTMLTableRowElement>("tr.input")) input(h, "align")!.value = saved.aligns.get(h.dataset.name!) ?? "";
  }

  /** `file` as a recording a merge takes, named `name`, or `name (2)` where another has that name. */
  async function inputOf(name: string, file: File, sidecar: File[], from: FromCapture | null): Promise<Input> {
    const src = registerFile(file, sidecar);
    const info = await recordingInfo(src);
    return { name: inputName(name, inputs.map((i) => i.name)), stem: file.name.replace(RECORDING, ""), file, sidecar, src, info, from };
  }

  /** Files added to merge with what the stage shows: a recording joins as it is, with its
   * sidecar's files, and a capture converts whole first. */
  async function add(list: File[], folder: string | null): Promise<void> {
    letGo();
    const a = added(list.map((f) => f.name), folder);
    if (a.add === "unzip") {
      const token = asked;
      const got = await unzipped(a, list, folder);
      if (token !== asked) return;
      if ("say" in got) say(got.say);
      else void add(got.files, got.folder);
      return;
    }
    if (!leaveEdits("Add another recording")) return;
    clear();
    const saved = tableFields();
    const before = inputs;
    const giveUp = (lead: string) => {
      inputs = before;
      say(lead);
    };
    try {
      if (inputs.length === 0) {
        if (!onStage) return;
        const added = rowsOf().flatMap((tr): FromCapture["added"] => {
          const own = derivedOf.get(tr)?.name;
          const name = own === undefined || !input(tr, "take")!.checked ? null : nameOf(own);
          return own === undefined || name === own ? [] : [[own, name]];
        });
        inputs = [await inputOf(onStage.name, onStage.file, onStage.sidecar, onStage.from && { ...onStage.from, added })];
      }
      if (a.add === "refuse") {
        giveUp(a.say);
        return;
      }
      for (const { recording, sidecar } of a.recordings) {
        const r = list[recording];
        inputs = [...inputs, await inputOf(r.name, r, sidecar.map((i) => list[i]), null)];
      }
      if (a.capture) convertToAdd(list, a.capture, saved, before);
      else await showMerge(saved, before);
    } catch (e) {
      giveUp(notAdded(e instanceof Error ? e.message : String(e)));
    }
  }

  /** A capture to add, converted whole, every channel under its own name, as the first capture is. */
  function convertToAdd(list: File[], c: CaptureFiles, saved: ReturnType<typeof tableFields>, before: Input[]): void {
    const giveUp = (lead: string, lines: string[] = []) => {
      end();
      inputs = before;
      say(lead, lines);
    };
    if ("refuse" in c) {
      giveUp(c.refuse);
      return;
    }
    const k = c.kind;
    const fs = c.files.map((i) => list[i]);
    const name = captureName(k, c.stem, fs[0].name);
    job({ op: "describe", kind: k, files: fs }, (m) => {
      if (m.op === "failed") giveUp(unreadToAdd(name, m.message));
      if (m.op !== "described") return;
      end();
      // A sidecar among the files goes with a recording there, not with the capture.
      const beside = besideCapture(list.map((f) => f.name).filter((n) => !SIDECAR.test(n))).map(([name, reason]) => ({ name, reason }));
      const described = { ...m.described, skipped: [...m.described.skipped, ...beside] };
      if (described.channels.length === 0) {
        giveUp(noChannels(name), described.skipped.map((s) => `${s.name}: ${s.reason}`));
        return;
      }
      const chosen: Settings = { ...DEFAULTS, channels: described.channels.map((c) => [c.name, c.name]) };
      work({ op: "convert", kind: k, files: fs, settings: chosen }, (done) => {
        if (done.op !== "converted") return;
        const file = new File([done.file], `${c.stem}.tickwave`);
        const converted = { file, codes: done.codes, seconds: done.seconds, settings: chosen };
        inputOf(name, file, [], { kind: k, files: fs, described, converted, added: [] }).then(
          (i) => {
            inputs = [...inputs, i];
            return showMerge(saved, before);
          },
          (e) => giveUp(addedUnopened(name, e instanceof Error ? e.message : String(e))),
        );
      });
    });
  }

  /** The merged recording's name, without .tickwave. */
  const mergedStem = () => mergedName(inputs.map((i) => i.stem));

  /** The recordings being merged, on one time axis in the view, which shapes them, and the table
   * that follows it. Where they can't share an axis, the page goes back to `before`. */
  async function showMerge(saved = tableFields(), before: Input[] = inputs): Promise<void> {
    let preview: { src: string; merged: MergedSource };
    try {
      preview = await previewMerge(inputs.map((i) => ({ src: i.src, stem: i.stem })));
    } catch (e) {
      inputs = before;
      say(notMerged(e instanceof Error ? e.message : String(e)));
      return;
    }
    const m = preview.merged;
    const info = m.mergedInfo;
    merged = m;
    result = null;
    onStage = null;
    mergeTable(info, m);
    restoreFields(saved);
    void open(preview.src, null, inputs.map((i) => i.name).join(" + "), false, (view) => {
      shapedView = view;
      shownNames = new Map(info.channels.map((c) => [c.name, c.name]));
      recordingTimebase = info.timebase;
      view.groups = inputs.map((input, k) => ({ name: input.name, channels: info.channels.filter((_, i) => m.origin(i).input === k).map((c) => c.name) }));
      view.shaping = true;
      for (const tr of rowsOf()) shapeRow(tr);
      for (const h of rows.querySelectorAll<HTMLTableRowElement>("tr.input")) alignRow(h);
      showTaken();
      showNames();
      view.addEventListener("tickwave-shape", (e) => {
        const d = (e as CustomEvent<{ shape: Record<string, ChannelShape>; aligns: Record<string, number>; channels: string[] }>).detail;
        fillShape(d.shape, d.channels);
        fillAligns(d.aligns);
      });
      byId("edit").hidden = true;
      save.textContent = `Save ${mergedStem()}.tickwave`;
      tookSaid = "";
      showTook();
      found.textContent = "";
      save.focus();
    });
  }

  /** The table for a merge: each recording's head, then its channels' rows. A derived channel
   * comes with its operands, and has no row. */
  function mergeTable(info: RecordingInfo, m: MergedSource): void {
    merging(true);
    saySetup("");
    byId("source").textContent = mergingHeading(inputs.length);
    byId("source-facts").textContent = mergingFacts(inputs.map((i) => ({ name: i.name, timebase: i.info.timebase, step: readingStep(i.info) })));
    const skipped = inputs.flatMap((i) => skippedIn(i.from?.described.skipped.map((s) => [s.name, s.reason] as const) ?? [], i.name));
    sayBeside(skipped, inputs.flatMap((i) => notesIn(i.from?.described.notes ?? [], i.name)));
    rows.replaceChildren(
      ...inputs.flatMap((recording, k) => {
        const head = document.createElement("tr");
        head.className = "input";
        head.dataset.input = String(k);
        head.dataset.name = recording.name;
        const th = Object.assign(document.createElement("th"), { colSpan: 5, scope: "colgroup" });
        const align = field("align", alignLabel(recording.name), "", 11);
        align.addEventListener("change", () => alignRow(head));
        const label = document.createElement("label");
        label.append("Aligned by ", align);
        const remove = Object.assign(document.createElement("button"), { type: "button", className: "button", textContent: "Remove" });
        remove.setAttribute("aria-label", removeLabel(recording.name));
        remove.addEventListener("click", () => removeInput(k));
        // Its alignment and Remove keep together, so neither wraps onto a line alone.
        const controls = Object.assign(document.createElement("span"), { className: "controls" });
        controls.append(label, remove);
        th.append(recording.name, controls);
        head.append(th);
        const own = info.channels.flatMap((c, i) => {
          const o = m.origin(i);
          return o.input === k && !(c.kind === "analog" && c.derived) ? [{ c, mine: recording.info.channels[o.channel] }] : [];
        });
        return [
          head,
          ...own.flatMap(({ c, mine }) => {
            const unit = c.kind === "analog" ? c.unit : null;
            const tr = channelRow(c.name, mine.name, c.kind === "analog", unit, recordingAbout(c.kind === "analog", unit));
            tr.dataset.input = String(k);
            tr.dataset.own = mine.name;
            return withTimes(tr);
          }),
        ];
      }),
    );
  }

  /** A recording's alignment, from its head's field, on the view. */
  function alignRow(head: HTMLTableRowElement): void {
    const v = shapedView;
    const tb = recordingTimebase;
    const f = input(head, "align")!;
    if (!v || !tb) return;
    const ticks = ticksOf(f.value, tb);
    f.setAttribute("aria-invalid", String(Number.isNaN(ticks)));
    if (Number.isNaN(ticks)) {
      say(badTime(head.dataset.name!));
      return;
    }
    clear();
    v.aligns = { [head.dataset.name!]: ticks ?? 0 };
  }

  /** The heads' fields from the view's alignments. */
  function fillAligns(aligns: Record<string, number>): void {
    const tb = recordingTimebase;
    if (!tb) return;
    for (const h of rows.querySelectorAll<HTMLTableRowElement>("tr.input")) {
      const a = aligns[h.dataset.name!] ?? 0;
      input(h, "align")!.value = a === 0 ? "" : timeOf(a, tb);
    }
  }

  /** Takes recording `k` out of the merge. With one left, the page shapes or shows it alone. */
  function removeInput(k: number): void {
    const saved = tableFields();
    inputs = inputs.filter((_, i) => i !== k);
    if (inputs.length >= 2) {
      void showMerge(saved);
      return;
    }
    const [last] = inputs;
    inputs = [];
    merged = null;
    if (last.from) {
      // The notes kept are the first capture's, whichever stays.
      if (last.from.converted !== capture) captureNotes = null;
      ({ kind, files, described: lastDescribed, converted: capture } = last.from);
      stem = last.stem;
      show(last.from.described);
      for (const d of last.from.converted.settings.derived) {
        const c = last.info.channels.find((c) => c.name === d.name);
        placeDerived(derivedRow(d, c?.kind === "analog" ? c.unit : ""));
      }
      restoreFields(saved);
      for (const [own, name] of last.from.added) {
        const tr = rowsOf().find((r) => r.dataset.source === own)!;
        if (name === null) input(tr, "take")!.checked = false;
        else input(tr, "name")!.value = name;
      }
      shapeCapture();
    } else {
      rows.replaceChildren();
      merging(false);
      onStage = { name: last.name, file: last.file, sidecar: last.sidecar, from: null };
      void open(last.src, null, last.name, false, undefined, null, null, last.sidecar.find((f) => /\.toml$/i.test(f.name)) ?? null);
    }
  }

  /** The table and the view as the merge's settings, or what is wrong with them. */
  function mergeSettings(): { inputs: MergeInput[]; settings: MergeSettings } | string {
    // First, so the field's mark is current whichever check below answers.
    const blockKib = blockKibOf();
    const v = shapedView;
    const tb = recordingTimebase;
    const m = merged;
    if (!v || !tb || !m) return MERGE_NOT_READY;
    const shape = v.shape;
    const aligns = v.aligns;
    const info = m.mergedInfo;
    const table: MergingRow[] = rowsOf().map((tr) => {
      const key = tr.dataset.source!;
      const i = info.channels.findIndex((c) => c.name === key);
      const c = i >= 0 ? info.channels[i] : undefined;
      const source = c ? info.sources?.[c.source ?? 0] : undefined;
      const s = shape[key];
      return {
        key,
        input: Number(tr.dataset.input),
        own: tr.dataset.own!,
        unit: c?.kind === "analog" ? (c.unit ?? "") : null,
        source: source ? { timebase: { num: source.timebase[0], den: source.timebase[1] }, step: readingStep(info, [i]) } : null,
        take: input(tr, "take")!.checked,
        name: input(tr, "name")!.value,
        typedUnit: input(tr, "unit")?.value ?? "",
        offset: s?.offset ?? 0,
        keep: s?.keep ?? null,
      };
    });
    const chosen = mergeChoice(inputs.map((i, k) => ({ name: i.name, timebase: i.info.timebase, q: m.ratios[k], align: aligns[i.name] ?? 0 })), tb, table);
    if (typeof chosen === "string") return chosen;
    const meta = metaField();
    if (typeof meta === "string") return meta;
    if (typeof blockKib === "string") return blockKib;
    const title = byId<HTMLInputElement>("title").value.trim() || null;
    const out: MergeInput[] = inputs.map((i, k) => ({ file: i.file, stem: i.stem, ...chosen.inputs[k], derived: i.from?.added ?? [], sidecar: i.sidecar }));
    const { units, offsets, keeps } = chosen;
    return { inputs: out, settings: { stem: mergedStem(), title, meta, level: byId<HTMLInputElement>("level").valueAsNumber, blockKib, units, offsets, keeps } };
  }

  /** Merges the inputs as `chosen` says, and saves the merge. */
  function runMerge(chosen: { inputs: MergeInput[]; settings: MergeSettings }): void {
    work({ op: "merge", ...chosen }, (done) => {
      if (done.op !== "merged") return;
      void showSaved(new File([done.file], `${mergedStem()}.tickwave`), [], done.seconds, done.report);
    });
  }

  // Save -----------------------------------------------------------------------------------------

  /** The page shapes a capture or a merge, which Save converts or merges first. */
  const making = () => shapedView !== null && result === null;
  const stageMenu = new Menu(
    "stage",
    "More for the recording",
    () => [
      { label: "Shape again", disabled: result === null || (capture === null && inputs.length < 2), run: shapeAgain },
      { label: "Trim every channel to the selection", disabled: !making(), run: trimAll },
      { label: "Use the setup of a recording…", disabled: !making() || inputs.length >= 2, run: () => setupFiles.click() },
      { label: "Download the sidecar", disabled: result === null || !editor, run: () => editor?.download() },
    ],
    () => null,
  );
  stageMenu.button.classList.add("button");
  byId("stage-more").replaceChildren(stageMenu.button, stageMenu.list);

  /** The sidecar's files by name, to bundle: the editor's hand-written file, or the one beside the
   * recording, and the generator files beside it. Null where there is none. */
  async function sidecarFiles(): Promise<Record<string, string> | null> {
    const files: Record<string, string> = {};
    const text = editor ? await editor.read() : null;
    const beside = onStage?.sidecar ?? [];
    const hand = beside.find((f) => /\.toml$/i.test(f.name));
    if (text !== null && editor) files[editor.name] = text;
    else if (hand) files[hand.name] = await hand.text();
    else return null;
    for (const f of beside) if (!/\.toml$/i.test(f.name)) files[f.name] = await f.text();
    return files;
  }

  /** `file` with `files`, its sidecar's, bundled in it, under its own name: a bundle is a recording.
   * Null where it can't be, which the page then says. */
  function bundled(file: File, files: Record<string, string>): Promise<File | null> {
    return new Promise((done) =>
      job({ op: "bundle", file, files }, (m) => {
        if (m.op === "bundled") {
          end();
          done(new File([file.slice(0, m.keep), m.tail], file.name));
        } else if (m.op === "failed") {
          end();
          say(`${file.name} couldn't be saved with what's on it: ${m.message}`);
          done(null);
        }
      }),
    );
  }

  /** Saves `file`, the recording on the stage, with its sidecar as it stands in it, to open as the
   * view stands. The file saved and the hand-written file's text it was saved with, or null where it
   * couldn't be. */
  async function saveWithSidecar(file: File): Promise<{ whole: File; kept: string } | null> {
    const at = editor;
    const now = await stands();
    const files = await sidecarFiles();
    const hand = files && Object.keys(files).find((name) => /\.toml$/i.test(name));
    if (!files || !hand) {
      say("There's no sidecar to save with the recording.");
      return null;
    }
    const kept = files[hand];
    files[hand] = await openingSo(registerFile(file, []), kept, now);
    const whole = await bundled(file, files);
    if (!whole) return null;
    download(whole);
    if (at?.name === hand) at.bundled(kept, whole.name);
    return { whole, kept };
  }

  /** Save: the recording saved before, with what has changed on it since, else a conversion or a
   * merge with the table's settings first, with the notes and decoders on the capture in it. Either
   * opens as the view stands. */
  async function saveRecording(): Promise<void> {
    const token = opened;
    const now = await stands();
    await editor?.settled();
    if (token !== opened || save.ariaDisabled) return;
    if (result) {
      const shown = result;
      const hand = editor?.text ?? null;
      const holds = resultHand !== null || (editor !== null && (editor.notes().length > 0 || editor.tables().length > 0));
      const window = now && windowIn(now.window, now.from, now.from);
      const same = window?.[0] === resultWindow?.[0] && window?.[1] === resultWindow?.[1];
      if (same && (hand === null || hand === resultHand || !holds)) {
        download(shown);
        return;
      }
      const saved = await saveWithSidecar(shown);
      if (saved && result === shown) [result, resultHand, resultWindow] = [saved.whole, saved.kept, window];
      return;
    }
    [standing, hiding] = [now, []];
    if (inputs.length >= 2) {
      const chosen = mergeSettings();
      if (typeof chosen === "string") say(chosen);
      else runMerge(chosen);
      return;
    }
    const c = capture;
    if (!c) return;
    const chosen = shapedSettings();
    if (typeof chosen === "string") {
      say(chosen);
      return;
    }
    carrying = carryingAt(chosen);
    hiding = chosen.channels.filter(([source]) => setupHides.has(source)).map(([, name]) => name);
    if (JSON.stringify(chosen) === JSON.stringify({ ...c.settings, offsets: [], keeps: [] })) {
      void showSaved(c.file, c.codes, c.seconds, null, carrying);
    } else run(chosen);
  }
  save.addEventListener("click", () => void saveRecording());

  settingsForm.addEventListener("submit", (e) => {
    e.preventDefault();
    save.click();
  });
  /** Every channel trimmed to the view's selection. */
  function trimAll(): void {
    const v = shapedView;
    const sel = v?.selection;
    if (!v || !sel) {
      say(SELECT_FIRST);
      return;
    }
    clear();
    const next: Record<string, ChannelShape> = {};
    for (const [name, s] of Object.entries(v.shape)) next[name] = { offset: s.offset, keep: { from: sel.start - s.offset, to: sel.end - s.offset } };
    v.shape = next;
    fillShape(v.shape);
    editor?.shaped();
  }
  byId("cancel").addEventListener("click", () => {
    letGo();
    end();
    idle();
  });
  splitMenu("choose", "More ways to choose", () => [{ label: "Choose a folder", run: () => folderInput.click() }]);
  splitMenu("add", "More ways to add", () => [{ label: "Add an export's folder", run: () => addFolder.click() }]);
  filesInput.addEventListener("change", () => {
    void take([...(filesInput.files ?? [])], null);
    filesInput.value = "";
  });
  folderInput.addEventListener("change", () => {
    const list = [...(folderInput.files ?? [])];
    // Only the folder's own files: an export keeps none in folders of its own.
    const own = list.filter((f) => f.webkitRelativePath.split("/").length === 2);
    void take(own, own[0]?.webkitRelativePath.split("/")[0] ?? null);
    folderInput.value = "";
  });
  addFiles.addEventListener("change", () => {
    void add([...(addFiles.files ?? [])], null);
    addFiles.value = "";
  });
  addFolder.addEventListener("change", () => {
    const list = [...(addFolder.files ?? [])];
    const own = list.filter((f) => f.webkitRelativePath.split("/").length === 2);
    void add(own, own[0]?.webkitRelativePath.split("/")[0] ?? null);
    addFolder.value = "";
  });
  // A capture or recording dropped on the stage joins what it shows.
  stage.addEventListener("dragover", (e) => {
    if (adding.hidden) return;
    e.preventDefault();
    stage.classList.add("over");
  });
  stage.addEventListener("dragleave", () => stage.classList.remove("over"));
  stage.addEventListener("drop", (e) => {
    stage.classList.remove("over");
    if (adding.hidden) return;
    e.preventDefault();
    if (e.dataTransfer) void dropped(e.dataTransfer).then(({ files, folder }) => add(files, folder));
  });
  attachedFile.addEventListener("change", () => {
    void take([...(attachedFile.files ?? [])], null);
    attachedFile.value = "";
  });
  for (const zone of [drop, attached]) {
    zone.addEventListener("dragover", (e) => {
      e.preventDefault();
      zone.classList.add("over");
    });
    zone.addEventListener("dragleave", () => zone.classList.remove("over"));
    zone.addEventListener("drop", (e) => {
      e.preventDefault();
      zone.classList.remove("over");
      if (e.dataTransfer) void dropped(e.dataTransfer).then(({ files, folder }) => take(files, folder));
    });
  }

  const q = new URLSearchParams(location.search);
  const src = q.get("src");
  if (src) {
    srcField.value = src;
    sidecarField.value = q.get("annotations") ?? "";
    // A local recording goes by its file's name, not by the address it is served at.
    const name = local ? fileNameOf(new URL(src, location.href)) : src;
    void open(src, q.get("annotations"), name, true, undefined, q.get("annotation"), q.get("window"), null, {}, q.get("persistence"));
    if (programs) {
      // Beside the recording, under the address only this run's page has.
      const at = new URL(".", new URL(src, location.href));
      at.protocol = "ws:";
      answerAt(at, (used) => told(here.querySelector("tickwave-view"), editor, used), programs.read);
    }
  }
}

/** A failure, in plain words. */
function explain(e: unknown, src: string, name: string): string {
  const error = e instanceof Error ? e : new Error(String(e));
  const url = new URL(src, location.href);
  switch (error.name) {
    case "TickwaveNotRecording":
      return explanation({ case: "not-recording", name });
    case "TickwaveUnfinished":
      return explanation({ case: "unfinished", name });
    case "TickwaveNoLoader":
      return explanation({ case: "no-loader", name });
    case "TickwaveNetworkError":
      return explanation({ case: "network", name, host: url.host, crossOrigin: url.origin !== location.origin });
    case "TickwaveHttpError":
      return explanation({ case: "http", url: url.href, status: /HTTP (\d+)/.exec(error.message)?.[1] ?? null });
    default:
      return explanation({ case: "other", message: error.message });
  }
}

/** Lets each view whose room site.css holds take its own height once it has first drawn. */
function releaseHeld(): void {
  for (const view of document.querySelectorAll("tickwave-view.held")) {
    view.addEventListener("tickwave-ready", () => view.classList.add("laid"), { once: true });
  }
}

// Last, once every binding above has its value.
if (document.body.classList.contains("viewer")) openPage();
releaseHeld();
