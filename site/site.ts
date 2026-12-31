// tickwave's site: the Open page, where a recording opens, or a capture converts and opens. Built by
// web/scripts/site.ts; "tickwave" is the tickwave.js beside this script. The project's face.js and
// header.js run the header.

import { bundledSidecar, loadDecoders, previewMerge, readSidecar, recordingInfo, registerFile, type ChannelShape, type GroupClock, type MergedSource, type PreviewNotes, type RecordingInfo, type TickwaveView } from "tickwave";
import { channelsText, parseCursors, parseWindow, unreadCursors } from "../web/src/attributes.ts";
import { CAPTURE, type CaptureOwn, type CaptureView } from "../web/src/elements/capture.ts";
import type { ViewStands } from "../web/src/elements/corner.ts";
import { download } from "../web/src/elements/dom.ts";
import type { DigitalAsk } from "../web/src/elements/levels-form.ts";
import { fileNameOf } from "../web/src/names.ts";
import { Names } from "../web/src/render/names.ts";
import { channelStart, readingStep } from "../web/src/source.ts";
import { toTicks } from "../web/src/time.ts";
import { of, tr, trMarkup, trN } from "../web/src/tr.ts";
import { githubAttachment } from "./attachment.ts";
import { MERGE_NOT_READY, addedUnopened, badTime, besideFacts, captureFacts, captureName, channelAbout, failed, inputName, mergeReport, mergedName, mergingFacts, mergingHeading, metaOf, noChannels, notAdded, notMerged, notesIn, passCount, passLabel, recordingAbout, settingTime, skippedIn, stored, takenProblem, took, trimmed, unread, unreadToAdd } from "./capture.ts";
import { ChannelSheet } from "./channel-sheet.ts";
import { copyOf, mended, upTo, type Mended } from "./cut-off.ts";
import { explanation, failureOf } from "./explain.ts";
import { chosen, dropped, inFolder } from "./chosen.ts";
import { remember } from "./recent.ts";
import { Start, type OneOf, type Refusal } from "./start.ts";
import { NO_HAND, RECORDING, SIDECAR, ZIP, added, besideCapture, capture as captureFiles, logic2Own, taken, type CaptureFiles } from "./files.ts";
import { cursorsText, linkQuery, stretch, type Linked } from "../web/src/link.ts";
import { ALIKE, placeOf } from "../web/src/two-clocks.ts";
import { levelGiven } from "../web/src/two-levels.ts";
import { mergeSettings as mergeChoice, type MergingRow } from "./merge-settings.ts";
import { Taking, read as ticksIn, type Fields, type Head, type Row, type Taken } from "./taking.ts";
import type { Analysis, DeclaredOverlay, DeclaredPersistence } from "../web/src/annotations.ts";
import { axisOf, carriedRows, carriedText, carry, opening, type Axis, type Kept, type Note, type Standing } from "./carry.ts";
import { takeSetup, type Setup, type Taken as SetupTaken } from "./setup.ts";
import { converter } from "./converter.ts";
import { converting } from "../web/src/convert/job.ts";
import type { Bundle } from "./decoded.ts";
import { operands, renamed, workedFrom } from "./derive.ts";
import { leaving } from "./alone.ts";
import { said, type SetupStand } from "./changes.ts";
import { Undo } from "./undo.ts";
import { attachEditor, declaring, edited, opensWithout, type Editor, type Sidecar } from "./editor.ts";
import { carriedLaid } from "./laid.ts";
import { answerAt, told } from "./viewing.ts";
import { WorkedOut, alone, captureChoices, recordingChoices } from "./worked-out.ts";
import { RecordingCorner, problems } from "./corner.ts";
import { closeButton, type Entry } from "../web/src/elements/sheet.ts";
import type { Role } from "../web/src/roles.ts";
import type { StartedWorker } from "../web/src/wasm/start.ts";
import { DEFAULTS, type ChannelInfo, type Derive, type Described, type Edit, type FromWorker, type MergeInput, type MergeSettings, type Settings, type SourceKind, type ToWorker } from "../web/src/convert/protocol.ts";

const byId = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;

/** How long a read goes on before the page says so, ms. */
const SLOW_MS = 400;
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

/** What Send says of a link that doesn't take along what was added, by what that is. */
const STAY: Record<NonNullable<Editor["added"]>, () => string> = {
  notes: () => tr("Your notes don't go along"),
  decoders: () => tr("Your decoders don't go along"),
  "expected errors": () => tr("Your expected errors don't go along"),
  "joined rows": () => tr("Your joined rows don't go along"),
  "persistence views": () => tr("Your persistence views don't go along"),
};

/** The Open page: a recording by its address or from files, or a capture converted here and opened. */
function openPage(): void {
  trMarkup(byId("main"));
  const storing = byId<HTMLFormElement>("storing");
  // Under a capture's rows in the view, so not always in the page.
  const [beneath, sourceFacts, rateMissing, mergeNote, skippedBox, setupSaid, tookLine] = ["beneath", "source-facts", "rate-missing", "merge-note", "skipped", "setup-said", "took"].map((id) => byId(id));
  const rateRow = byId("rate-row");
  const rateField = byId<HTMLInputElement>("rate");
  const [saveAs, titleField, levelField, blockField] = ["save-as", "title", "level", "block"].map((id) => byId<HTMLInputElement>(id));
  const metaBox = byId<HTMLTextAreaElement>("meta");
  const storedBy = [levelField, blockField, rateField];
  const running = byId("running");
  const bar = byId<HTMLProgressElement>("bar");
  const stage = byId("stage");
  const save = byId<HTMLButtonElement>("save");
  const found = byId("found");
  const here = byId("view");
  const addFiles = byId<HTMLInputElement>("add-files");
  const addFolder = byId<HTMLInputElement>("add-folder");
  const { say, clear } = problems(byId("problem"));
  const report = problems(found);
  /** Served by `tickwave open`, which names the recording by an address that lasts as long as it runs. */
  const local = new URLSearchParams(location.search).has("local");
  /** Where `tickwave open` takes the sidecar's hand-written file back. */
  const saveTo = local ? new URLSearchParams(location.search).get("save") : null;
  /** The modules of decoders it serves with the recording, and what it says of those that don't load. */
  const modules = local ? new URLSearchParams(location.search).getAll("module") : [];
  const unloaded = loadModules(modules);
  let editor: Editor | null = null;
  /** Whether another recording or capture can join the one shown. */
  let joins = false;
  /** Counts the recordings asked for: one asked for later makes an earlier one's answer stale. */
  let opened = 0;
  /** Counts what the reader chose or dropped, likewise: a recording is read before it opens. */
  let asked = 0;
  let kind: SourceKind = "saleae";
  let files: File[] = [];
  /** The recording's name, without .tickwave: the export's folder, or the capture file's. */
  let stem = "capture";
  let channels: ChannelInfo[] = [];
  let recordingTimebase: { num: number; den: number } | null = null;
  /** The view of the recording converted here, whose rows are its channels' table, and what it takes
   * of that. */
  let shapedView: TickwaveView | null = null;
  let shapedRows: CaptureView | null = null;
  let worker: StartedWorker | null = null;
  /** The capture converted whole, every channel under its own name: what the view shapes, and
   * what Save keeps when nothing is changed. */
  let capture: Conversion | null = null;
  /** The recording Save keeps once the page shows what was saved. */
  let result: File | null = null;
  /** The hand-written file `result` holds, where Save put one in it. */
  let resultHand: string | null = null;
  /** Puts back the recording as it came, where the one shown has a channel worked out here, or is
   * without one that was, and no file has it so yet. */
  let reworked: (() => void) | null = null;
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
    /** Those that the reader removed, which its file still has. */
    removed: string[];
  }
  /** What was on a recording as others were added to it, which it has again where it's left alone. */
  interface Held {
    /** The hand-written file, and the agents' notes that the reader took out. */
    text: string;
    gone: readonly string[];
    /** The decoders hidden. */
    hidden: readonly string[];
    /** Its sidecar with all of that, for the merge. */
    files: File[];
    unsaved: Editor["unsaved"];
    /** Whether the file is another than came with the recording, saved or not. */
    altered: boolean;
    reworked: (() => void) | null;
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
    held: Held | null;
  }
  /** The recording the stage shows, where it is one from this computer that another can join. */
  let onStage: { name: string; file: File; sidecar: File[]; from: FromCapture | null } | null = null;
  /** The recordings being merged, two or more; empty otherwise. */
  let inputs: Input[] = [];
  /** Their preview, which the view shapes. */
  let merged: MergedSource | null = null;
  /** Ends the read of what comes along with them. */
  let along = new AbortController();

  /** Why nothing takes the recording's place while a note is half written, which would go with it. */
  const WRITING = tr("Add the note you're writing first, or drop it.");
  /** Whether the job under way makes what takes the place of the recording shown. */
  let replacing = false;
  /** How much else that ends in another recording is under way. */
  let stills = 0;
  /** Keeps the view from the reader meanwhile, as what they changed on it would be lost, and Save and
   * Send, which would end the job. */
  const keepStill = () => void (here.inert = corner.awaits = replacing || stills > 0);
  async function still<T>(over: Promise<T>): Promise<T> {
    stills++;
    keepStill();
    try {
      return await over;
    } finally {
      stills--;
      keepStill();
    }
  }
  /** Takes back what the job under way was started for, where it ends with nothing made. */
  let undo: (() => void) | null = null;
  const end = () => {
    worker?.terminate();
    worker = null;
    replacing = false;
    keepStill();
    const taken = undo;
    undo = null;
    taken?.();
  };
  const idle = () => {
    running.hidden = true;
    taking.inert = storing.inert = corner.inert = false;
  };
  const start = new Start({
    take: (files, folder) => void take(files, folder),
    address: (src, annotations) => void fromAddress(src, annotations),
    open: () => (stage.hidden ? null : { name: corner.called, file: onStage?.file ?? null }),
    back() {
      // A GitHub attachment's steps took the page's address.
      if (linked) relink();
      else history.replaceState(null, "", location.pathname);
      corner.focus();
    },
  });

  // Beside the plot: the notes' list.
  const list = byId("editor");
  const showList = async (on: boolean) => {
    if (on && (await editor?.read()) == null) return;
    list.hidden = !on;
  };
  list.prepend(closeButton(() => void showList(false)));

  /** Puts away whatever the page was showing or doing, for what was just asked. */
  const reset = () => {
    opened++;
    steps.forget();
    editor?.close();
    editor = null;
    shapedView = shapedRows = null;
    end();
    idle();
    clear();
    corner.leave();
    report.clear();
    oneChannel.shut();
    storing.hidden = stage.hidden = list.hidden = true;
    joins = false;
    reworked = null;
    here.replaceChildren();
  };

  /** A recording opened by its address: what the page's address and its link to share name, but
   * for the persistence view, which `relink` adds as the view shows it. Null for files from this
   * computer. */
  let linked: Linked | null = null;
  /** The window the view opened at by itself, which its address needn't name. */
  let stood: { start: number; end: number } | null = null;
  /** The persistence views that its sidecar has, by their ids, null until it's read: a link names no
   * other. */
  let laid: readonly string[] | null = null;
  const address = (): Linked => {
    const shown = here.querySelector("tickwave-view")?.getAttribute("persistence");
    return { ...linked!, persistence: shown != null && (laid?.includes(shown) ?? true) ? shown : null };
  };
  const relink = () => {
    if (!linked) return;
    history.replaceState(null, "", `?${linkQuery(address())}${local ? "&local" : ""}`);
    corner.follow();
  };
  /** The page's address over the stretch the view shows now, with its cursors as they stand. */
  function linkHere(): string {
    const view = here.querySelector<TickwaveView>("tickwave-view");
    const now: { window?: string; cursors?: string | null } = {};
    if (view && stood) {
      const at = view.window;
      if (at.start !== stood.start || at.end !== stood.end) now.window = stretch(at);
      now.cursors = cursorsText(view.cursors);
    }
    return new URL(`?${linkQuery({ ...address(), ...now })}`, location.href).href;
  }

  /** Opens `src`, with its sidecar at `annotations` or a local recording's own, at annotation `at`
   * if one is given, over `span` ("1000 2000" in ticks, or times) if that is, with A and B at
   * `marks` and showing persistence view `persistence` if those are. A converted recording shows with its Save button, which takes
   * the focus; another, its view. */
  async function open(
    src: string,
    annotations: string | null,
    name: string,
    link: boolean,
    converted?: (view: TickwaveView) => HTMLElement,
    at: string | null = null,
    span: string | null = null,
    hand: File | null = null,
    extra: Pick<Sidecar, "movedBy" | "held" | "written" | "again"> = {},
    persistence: string | null = null,
    marks: string | null = null,
  ): Promise<void> {
    reset();
    start.leave();
    const token = opened;
    let info: RecordingInfo;
    try {
      info = await recordingInfo(src);
    } catch (e) {
      if (token === opened) {
        start.refuse(converted ? { of: name, say: tr("The recording was made, but it won't open: {why}", { why: e instanceof Error ? e.message : String(e) }) } : await refusalOf(e, src, name));
      }
      return;
    }
    // The view reads its tables with them.
    const noDecoders = (await unloaded).splice(0);
    if (token !== opened) return;
    if (noDecoders.length > 0) say(noDecoders[0], noDecoders.slice(1));
    const view = document.createElement("tickwave-view") as TickwaveView;
    view.editor = true;
    view.setAttribute("src", src);
    if (annotations) view.setAttribute("annotations", annotations);
    if (persistence) view.setAttribute("persistence", persistence);
    view.setAttribute("open", "");
    // For its export: the page shows no summary, so no link.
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
          if (token === opened) say(tr("The sidecar has problems, so the recording shows without what breaks a rule:"), [...sidecar, ...noDecoders]);
        });
      } else say(explain(error, src, name), noDecoders);
    });
    view.addEventListener("tickwave-summary", () => {
      const title = view.summary?.title;
      if (token === opened && title) corner.title(title);
    });
    stood = laid = null;
    view.addEventListener("tickwave-ready", () => {
      stood = view.window;
      steps.begins("setup");
    }, { once: true });
    for (const moved of ["tickwave-window", "tickwave-cursor"]) view.addEventListener(moved, () => corner.follow());
    here.append(view);
    corner.enter(view, info, name);
    view.addEventListener("tickwave-persistences", (e) => {
      if (token !== opened) return;
      // A table that is nowhere, or no longer, leaves the timeline shown, as the view says, and the
      // link names none.
      const asked = view.getAttribute("persistence");
      laid = (e as CustomEvent<{ persistences: { id: string; label: string }[] }>).detail.persistences.map((t) => t.id);
      if (asked !== null && !laid.includes(asked) && !editor?.views.has(asked)) view.removeAttribute("persistence");
      relink();
    });
    view.addEventListener("tickwave-persistence", relink);
    const recording = link ? fileNameOf(new URL(src, location.href)) || "recording.tickwave" : name;
    // Beside the recording, or opened with it, the files a sidecar includes are the reader's already.
    const inside = info.bundled && !annotations && !hand ? insideWith : undefined;
    editor = attachEditor(view, info, { src, recording, annotations, file: hand, save: link ? saveTo : null, whole: !link, inside, ...extra }, {
      asked: () => steps.asked(),
      laid: () => steps.changes("laid"),
      rewritten: (was, is) => steps.rewritten(was, is),
      changed: showUnsaved,
      done: (says, whole) => corner.state(says, whole),
      refused: say,
      reads: clear,
    });
    const spec = parseWindow(span);
    const ticks = spec?.kind === "span" ? { start: toTicks(spec.start, info.timebase), end: toTicks(spec.end, info.timebase) } : null;
    // The stretch wins over the annotation's own, and draws while that is looked for.
    if (span) view.setAttribute("window", span);
    const placed = parseCursors(marks);
    if (placed) {
      const [a, b] = placed.map((t) => t && toTicks(t, info.timebase));
      view.cursors = { a, b };
    } else if (marks) say(unreadCursors(marks));
    if (at) void view.show(at, ticks);
    stage.hidden = false;
    // A recording from this computer can take another to merge with; one by its address can't.
    joins = !link;
    const next = converted?.(view) ?? view;
    showUnsaved();
    // Once the view has drawn it has the focus, so its keys work at once. After a conversion the
    // focus goes to `next`, unless the reader has gone on to a channel's name.
    view.addEventListener(
      "tickwave-ready",
      () => {
        if (link && !local) void remember(src, annotations, calledAt(src, name), info);
        // Not under a press, whose own focus stays, nor from what the corner has dropped down, which
        // shuts as the focus leaves it. A finger has no keys to give it.
        if (matchMedia("(pointer: coarse)").matches && document.activeElement === document.body) return;
        if (token !== opened || corner.open || document.documentElement.matches(":active")) return;
        if (next === view || !document.activeElement || document.activeElement === document.body) next.focus({ preventScroll: true });
      },
      { once: true },
    );
    linked = link ? { src, annotations, annotation: at, window: span, cursors: marks, save: saveTo, modules } : null;
    if (link) relink();
    else history.replaceState(null, "", location.pathname);
  }

  /** The table's settings, moves and trims as the capture came, or as Save last took them. */
  let settled = "";
  const setNow = () => JSON.stringify([corner.named, inputs.length >= 2 ? mergeSettings() : shapedSettings()]);
  /** Whether a capture or a merge has names, moves or other settings no saved recording holds. */
  const unsavedSettings = () => making() && setNow() !== settled;
  /** Whether to go on where what the reader did, which `asks` asks about, puts away annotations or
   * decoders that aren't saved; with no `asks`, for another recording, a capture's settings too. */
  const leaveEdits = (asks?: string) => {
    const unsaved = editor?.unsaved ?? heldNow().find((h) => h.unsaved)?.unsaved;
    const lost =
      unsaved === "annotations"
        ? tr("The annotations have changes that aren't saved.")
        : unsaved
          ? tr("The persistence views have changes that aren't saved.")
          : reworked || heldNow().some((h) => h.reworked)
            ? tr("The channels have changes that aren't saved.")
            : asks === undefined && unsavedSettings()
              ? tr("This capture has changes that aren't saved.")
              : null;
    return lost === null || confirm(`${lost} ${asks ?? tr("Open another recording and lose them?")}`);
  };
  /** What the merge being made is to take along. */
  const heldNow = () => (making() ? inputs.flatMap((i) => i.held ?? []) : []);
  window.addEventListener("beforeunload", (e) => {
    if (unsavedSettings() || reworked || heldNow().some((h) => h.unsaved || h.reworked)) e.preventDefault();
  });
  function shapeAgain(): void {
    // What was saved since is in the file, and not on the capture.
    const since = editor?.unsaved === null && !reworked && editor.added !== null;
    if (since ? !confirm(tr("The annotations saved since aren't on the capture. Shape again without them?")) : !leaveEdits(tr("Shape again and lose them?"))) return;
    if (inputs.length >= 2) void showMerge();
    else shapeCapture();
  }

  /** What the page calls the recording at `src`, which it knows as `name`: its file's name. */
  const calledAt = (src: string, name: string) => {
    const url = new URL(src, location.href);
    return url.protocol === "blob:" ? name : fileNameOf(url) || url.host;
  };

  /** The recording at `src`, once it has shown that it opens: else what is open stays. */
  async function fromAddress(src: string, annotations: string | null): Promise<void> {
    letGo();
    const attachment = githubAttachment(src);
    if (attachment !== null) return start.attached(src, attachment);
    const token = asked;
    const slow = setTimeout(() => token === asked && sayReading(calledAt(src, src)), SLOW_MS);
    const why = await unopened(src, src).finally(() => clearTimeout(slow));
    if (token !== asked) return;
    if (!worker) idle();
    if (why) return start.refuse(why);
    if (!leaveEdits()) return start.back();
    inputs = [];
    merged = null;
    onStage = null;
    result = null;
    void open(src, annotations, src, true);
  }

  /** Why the recording at `src`, which goes by `name`, doesn't open, or null; `file`, with its
   * `sidecar`, where it is from this computer. */
  async function unopened(src: string, name: string, file: File | null = null, sidecar: File[] = []): Promise<Refusal | null> {
    try {
      await recordingInfo(src);
      return null;
    } catch (e) {
      return refusalOf(e, src, name, file, sidecar);
    }
  }

  /** What `e` says of that recording. One cut off can be repaired: from this computer, what is left
   * of it is read here; at an address, once the reader asks, as that fetches it whole. */
  async function refusalOf(e: unknown, src: string, name: string, file: File | null = null, sidecar: File[] = []): Promise<Refusal> {
    const [why, of] = [failureOf(e, src, name), calledAt(src, name)];
    const say = explanation(why);
    if (why.case !== "unfinished") return { of, say };
    if (!file) return { of, say, cut: { left: null, repair: () => void repairAt(src, of) } };
    const m = await read({ op: "repair", file, stem: copyOf(file.name) }, file.name);
    if (m.op !== "repaired") return { of, say: explanation({ case: "unrepairable", name: of, message: failure(m) }) };
    const made = mended(file, m.repaired);
    const left = registerFile(made.copy, []);
    return { of, say, cut: { left: { src: left, to: upTo(await recordingInfo(left)) }, repair: () => keepRepaired(made, sidecar) } };
  }

  /** Repairs the recording cut off at `src`, fetched whole. */
  async function repairAt(src: string, name: string): Promise<void> {
    const file = await fetched(src, name);
    const why = file && (await unopened(registerFile(file, []), name, file));
    if (why?.cut) why.cut.repair();
    else if (why) start.refuse(why);
  }

  /** Downloads a repaired copy, and opens it. */
  function keepRepaired({ copy, said }: Mended, sidecar: File[]): void {
    download(copy.name, copy);
    if (!leaveEdits()) return start.back();
    inputs = [];
    merged = null;
    openOne(copy, sidecar, () => {
      corner.state(tr("Saved"), tr("Downloaded {file}", { file: copy.name }));
      if (said.length > 0) report.say(tr("In {file}:", { file: copy.name }), said);
      return byId("name");
    });
  }

  /** Says why something came to nothing, where the reader looks. */
  const amiss = (why: Refusal) => (start.shown ? start.refuse(why) : say(why.say, why.lines));

  /** What a set of files does: it opens, or lists its recordings, or says why it does neither. */
  type Readied = (() => void) | { list: OneOf[] } | Refusal;

  /** What was chosen or dropped: a recording opens, a capture converts first, and a zip opens as
   * its files would. It is read before anything is put away: what is open stays, with nothing asked,
   * where the files open as nothing, and while there are several to choose from. */
  async function take(list: File[], folder: string | null, asks?: string): Promise<void> {
    letGo();
    const token = asked;
    const got = await readied(list, folder);
    if (token !== asked) return;
    if ("say" in got) return start.refuse(got);
    if ("list" in got) return start.several(got.list);
    if (!leaveEdits(asks)) return start.back();
    inputs = [];
    merged = null;
    got();
  }

  /** What a set of files opens as, by `taken`, read as far as shows whether it opens: what shows it,
   * or why nothing does. A Saleae export's files take their zip's name if no folder gives one. */
  async function readied(list: File[], folder: string | null): Promise<Readied> {
    const t = taken(list.map((f) => f.name));
    switch (t.take) {
      case "refuse":
        return { of: nameOf(list, folder), say: t.say, steps: logic2Own(list.map((f) => f.name)) };
      case "open": {
        const [r, sidecar] = [list[t.recording], t.sidecar.map((i) => list[i])];
        return (await unopened(registerFile(r, []), r.name, r, sidecar)) ?? (() => openOne(r, sidecar));
      }
      case "pick":
        return {
          list: t.members.map(({ recording, hand }) => ({
            file: list[recording],
            src: registerFile(list[recording], []),
            sidecar: hand === null ? [] : [hand, ...t.jsonl].map((i) => list[i]),
          })),
        };
      case "convert":
        return described(list, folder);
      case "unzip": {
        const got = await unzipped(t, list, folder);
        return "say" in got ? got : readied(got.files, got.folder);
      }
    }
  }

  /** What the page calls the files `list`, together. */
  const nameOf = (list: readonly File[], folder: string | null) => folder ?? (list.length === 1 ? list[0].name : trN(list.length, "{n} file", "{n} files", { n: list.length }));

  /** The files of the zips among `list`, out of their folders, after the rest of it. A Saleae
   * export's files take the first zip's name if no folder gives one. */
  async function unzipped(of: { zips: readonly number[]; rest: readonly number[] }, list: File[], folder: string | null): Promise<{ files: File[]; folder: string } | Refusal> {
    const zips = of.zips.map((i) => list[i]);
    const files = of.rest.map((i) => list[i]);
    for (const zip of zips) {
      const m = await read({ op: "unzip", file: zip, ends: OPENED }, zip.name);
      if (m.op !== "unzipped") return { of: zip.name, say: tr("{file} couldn't be unzipped: {why}.", { file: zip.name, why: failure(m) }) };
      if (m.files.length === 0) {
        return { of: zip.name, say: tr("{file} holds nothing to open or convert: no .tickwave recording, and no capture (a Saleae export's .bin files, a sigrok .sr file, or a .vcd or .csv file).", { file: zip.name }) };
      }
      files.push(...m.files);
    }
    return { files, folder: folder ?? zips[0].name.replace(ZIP, "") };
  }

  /** What went wrong, of an answer that isn't the one asked for. */
  const failure = (m: FromWorker) => (m.op === "failed" ? m.message : tr("the converter gave no answer"));

  /** The worker reading what was chosen last, beside any job under way, which goes on. */
  let reader: StartedWorker | null = null;
  /** Lets go of what was chosen before and is still being read. */
  const letGo = () => {
    asked++;
    reader?.terminate();
    reader = null;
    if (!worker) idle();
  };
  /** How many the pass under way takes, how many have passed, and whether it says so. */
  let [total, passed, counts] = [0, 0, true];
  /** Shows a pass that starts, or that goes on. */
  function advance(m: Extract<FromWorker, { op: "start" | "step" }>, merging = false): void {
    if (m.op === "start") {
      byId("pass").textContent = passLabel(m.pass, m.channel, merging);
      [total, passed, counts] = [m.total, 0, m.pass !== "read"];
      bar.max = Math.max(total, 1);
    } else passed += m.n;
    // One that can't say how far it is.
    if (total === 0) bar.removeAttribute("value");
    else bar.value = passed;
    byId("count").textContent = m.op === "start" || !counts ? "" : passCount(passed, total);
  }
  /** Says that `what` starts, which can't say yet how far it is. */
  const starting = (what: string) => {
    clear();
    byId("pass").textContent = what;
    byId("count").textContent = "";
    bar.removeAttribute("value");
    running.hidden = false;
  };
  /** Says that `name` is being read, for one that takes a while. */
  const sayReading = (name: string) => starting(tr("Reading {name}", { name }));
  /** The converter's answer to `message`, about the file or folder `name`, which the page says it is
   * reading once that takes a while. No answer once `letGo` has let go of it. */
  const read = (message: ToWorker, name: string) =>
    new Promise<FromWorker>((answer) => {
      const slow = setTimeout(() => reader === w && !worker && sayReading(name), SLOW_MS);
      const done = (m: FromWorker): void => {
        clearTimeout(slow);
        if (reader !== w) return;
        w.terminate();
        reader = null;
        if (!worker) idle();
        answer(m);
      };
      const on = (m: FromWorker) => (m.op === "start" || m.op === "step" ? advance(m) : done(m));
      const w = (reader = converter("tickwave reader", message, on, (why) => done({ op: "failed", message: why })));
    });

  function openOne(r: File, sidecar: File[], shown?: () => HTMLElement, at: ViewStands | null = null, again?: Sidecar["again"]): void {
    // Another recording: what Save saved last is not this one.
    result = null;
    onStage = { name: r.name, file: r, sidecar, from: null };
    void open(registerFile(r, sidecar), null, r.name, false, (view) => {
      if (at) corner.view?.stand(at);
      return shown?.() ?? view;
    }, null, null, sidecar[0] ?? null, { again });
  }

  /** Starts one job in a worker of its own. `unmade` runs if it ends with nothing made, whatever
   * ends it: a failure, Cancel, another job or another recording. */
  const job = (message: ToWorker, on: (m: FromWorker) => void, unmade: (() => void) | null = null) => {
    end();
    undo = unmade;
    replacing = message.op !== "bundle" && message.op !== "derive";
    keepStill();
    const w = (worker = converter("tickwave converter", message, (m) => worker === w && on(m), (why) => {
      if (worker !== w) return;
      end();
      idle();
      say(tr("The converter stopped: {why}.", { why }));
    }));
  };

  /** A capture, as far as what it holds: what converts it, or why nothing does. */
  async function described(list: File[], folder: string | null): Promise<Readied> {
    const chosen = captureFiles(list.map((f) => f.name), folder);
    if ("refuse" in chosen) return { of: nameOf(list, folder), say: chosen.refuse };
    const from = chosen.files.map((i) => list[i]);
    const name = captureName(chosen.kind, chosen.stem, from[0].name);
    const m = await read({ op: "describe", kind: chosen.kind, files: from }, name);
    if (m.op !== "described") return { of: name, say: unread(chosen.kind, from[0].name, failure(m)) };
    const beside = besideCapture(list.map((f) => f.name)).map(([name, reason]) => ({ name, reason }));
    const holds: Described = { ...m.described, skipped: [...m.described.skipped, ...beside] };
    if (holds.channels.length === 0) return { of: name, say: noChannels(name), lines: holds.skipped.map((s) => `${s.name}: ${s.reason}`) };
    return () => {
      reset();
      start.show();
      capture = null;
      captureNotes = null;
      ({ kind, stem } = chosen);
      files = from;
      lastDescribed = holds;
      // Every channel at once, as the capture names them: the view shows the result, and the table
      // beside it shapes the next conversion.
      show(holds, true);
      run(settings() as Settings);
    };
  }

  function sayBeside(skipped: (readonly [string, string])[], notes: string[]): void {
    skippedBox.textContent = besideFacts(skipped, notes);
    skippedBox.hidden = skippedBox.textContent === "";
  }

  /** The capture's channels in the table, `fresh` for one just chosen. */
  function show(described: Described, fresh: boolean): void {
    channels = described.channels;
    setupHides = new Set();
    saySetup("");
    // An analog channel the capture gives no unit: its values have none until one is typed in.
    const unitless = channels.filter((c) => c.analog && !c.unit).map((c) => c.name);
    sourceFacts.textContent = captureFacts(kind, channels.length, unitless);
    const skipped = described.skipped.map((s) => [s.name, s.reason] as const);
    taking.put(channels.map((c) => ({ key: c.name, own: c.name, input: 0, analog: c.analog, unit: c.unit, about: channelAbout(c.analog, c.count) })));
    sayBeside(skipped, described.notes);
    rateRow.hidden = rateMissing.hidden = !described.rateMissing;
    rateField.value = "";
    corner.call(stem, fresh);
    settled = JSON.stringify([stem, settings()]);
  }

  const taking = new Taking(beneath, {
    taken: showTaken,
    named: showNames,
    changed() {
      steps.changed("setup");
      void workOutAgain();
    },
    shaped(row) {
      shapeRow(row);
      steps.changed("setup");
    },
    aligned(head) {
      alignRow(head);
      steps.changed("setup");
    },
    hold: (name) => shapedView?.hold(name),
    open: (row) => oneChannel.toggle(row),
    remove: removeInput,
    folded: (names) => shapedRows?.fold(names),
  });
  const oneChannel = new ChannelSheet(byId("channel"), {
    cut: (key) => shapedRows?.cut(key),
    own: (row) => taking.ownOf(row),
    about: (row) => taking.about(row),
    change: (row) => corner.view?.digital(row.key),
    remove(row) {
      const user = taking.rows.find((r) => r.derive && r !== row && operands(r.derive).includes(row.key));
      if (user) {
        say(tr("{name} is worked out from {other}: remove it first.", { name: taking.called(user.key).shown, other: taking.called(row.key).shown }));
        return;
      }
      clear();
      taking.remove(row);
      giveRows();
      steps.changed("setup");
    },
  });

  /** The table in the view's rows, `info` the recording it shows. */
  function giveRows(): void {
    const v = shapedView;
    const info = merged?.mergedInfo ?? captureInfo;
    if (!v || !info) return;
    storing.hidden = false;
    shapedRows = (v as unknown as { [CAPTURE](own: CaptureOwn): CaptureView })[CAPTURE](taking.own(info));
    shapedRows.fold(taking.folded);
    for (const r of taking.rows) if (!r.analog) void shapedRows.edges(r.key).then((n) => n !== null && taking.edges(r.key, n));
    showTaken();
    showNames();
  }

  /** What Save would make of the capture or the merge shown; null where there's none, or the view hasn't
   * drawn it yet. */
  function setupNow(): SetupStand | null {
    const v = shapedView;
    if (!v || !stood || !making()) return null;
    const { rows, mets } = taking.fields(null);
    const shapes = v.shape;
    return {
      rows: taking.rows.map(({ key, times }) => {
        const { take, name, unit } = rows.get(key)!;
        return { key, take, name, unit, shape: times ? (shapes[key] ?? null) : null };
      }),
      aligns: v.aligns,
      clocks: v.clocks,
      mets: [...mets],
      as: saveAs.value,
      title: titleField.value,
      meta: metaBox.value,
      stored: storedBy.map((f) => f.value),
      hides: [...setupHides],
      took: setupSaid.textContent!,
    };
  }

  /** The capture's or the merge's setup as `to` has it. */
  function setUp(to: SetupStand): void {
    const [v, tb] = [shapedView, recordingTimebase];
    if (!v || !tb) return;
    const others = taking.stand(to.rows.map((r) => r.key));
    taking.restore({ rows: new Map(to.rows.map((r) => [r.key, { ...r, times: [] }])), aligns: new Map() });
    v.clocks = { ...Object.fromEntries(Object.keys(v.clocks).map((name) => [name, null])), ...to.clocks };
    v.aligns = to.aligns;
    v.shape = Object.fromEntries(to.rows.flatMap((r) => (r.shape ? [[r.key, r.shape]] : [])));
    taking.fill(v.shape, tb);
    taking.fillAligns(v.aligns, tb);
    taking.fillClocks(v.clocks);
    [saveAs.value, titleField.value, metaBox.value] = [to.as, to.title, to.meta];
    for (const [i, f] of storedBy.entries()) f.value = to.stored[i];
    setupHides = new Set(to.hides);
    saySetup(to.took);
    clear();
    if (others || to.mets.length > 0) {
      taking.fillMets({ mets: new Map(to.mets), timebase: tb }, tb);
      giveRows();
    } else {
      showTaken();
      showNames();
    }
    oneChannel.again();
    editor?.shaped();
    showUnsaved();
    void workOutAgain();
  }

  /** Each name as typed, on the view, until Save gives the recording it. */
  function showNames(): void {
    const v = shapedView;
    if (!v) return;
    const names = taking.names();
    for (const [i, c] of (merged?.mergedInfo.channels ?? []).entries()) {
      const typed = addedAs(i);
      if (typed) names[c.name] = typed;
    }
    v.names = names;
  }

  /** The name the merge's channel `i` had in the table of the capture it was worked out on: null
   * where it wasn't taken there, undefined for any other channel and where it keeps its own. */
  function addedAs(i: number): string | null | undefined {
    const o = merged!.origin(i);
    const from = inputs[o.input];
    const own = from.info.channels[o.channel].name;
    return from.from?.added.find(([name]) => name === own)?.[1];
  }

  /** The view shows the channels in the table's order, those not taken pale. */
  function showTaken(): void {
    showTook();
    const v = shapedView;
    if (!v) return;
    const names = taking.rows.map((r) => r.key);
    const kept = new Set(taking.taken.map((r) => r.key));
    // A derived channel stands after its first operand, and is kept while its operands are.
    for (const [i, c] of (merged?.mergedInfo.channels ?? []).entries()) {
      if (c.kind !== "analog" || !c.derived || addedAs(i) === null) continue;
      names.splice(names.indexOf(c.derived.operands[0]) + 1, 0, c.name);
      if (c.derived.operands.every((n) => kept.has(n))) kept.add(c.name);
    }
    const text = channelsText(names);
    if (v.getAttribute("channels") !== text) v.setAttribute("channels", text);
    shapedRows?.take(kept);
  }

  /** A row's move and trim, from its fields, on the view. */
  function shapeRow(row: Row): void {
    const [v, tb] = [shapedView, recordingTimebase];
    if (!v || !tb || !row.times) return;
    const asked = taking.shapeOf(row.times, tb);
    if (!asked) {
      say(badTime(row.key === row.own ? taking.ownOf(row).shown : row.key));
      return;
    }
    clear();
    v.shape = { [row.key]: asked };
    taking.fill(v.shape, tb);
    showTook();
    editor?.shaped();
  }

  /** The table's times from the view's shapes, and its rows in the view's order. */
  function fillShape(shape: Record<string, ChannelShape>, order: readonly string[]): void {
    if (!recordingTimebase) return;
    taking.fill(shape, recordingTimebase);
    taking.order(order);
    showTook();
  }

  /** The metadata field's lines, or what is wrong with one, the field marked so. */
  function metaField(): [string, string][] | string {
    const meta = metaOf(metaBox.value);
    metaBox.setAttribute("aria-invalid", String(typeof meta === "string"));
    return meta;
  }

  /** Field `f` of how it's stored, in what the name drops down. */
  function storingAt(f: HTMLElement): void {
    corner.about.show();
    f.closest("details")?.setAttribute("open", "");
    f.focus();
  }
  rateMissing.querySelector("button")!.addEventListener("click", () => storingAt(rateField));

  /** The field of how it's stored that the last settings asked for found wrong. */
  let faultAt: HTMLElement | null = null;

  /** Says why Save writes nothing, at the field it is about where that is shut away. */
  function refuse(why: string): void {
    say(why);
    if (faultAt) storingAt(faultAt);
  }

  /** The block size from its field, or what is wrong with it, the field marked so. */
  function blockKibOf(): number | string {
    const kib = blockField.valueAsNumber;
    const bad = !(Number.isInteger(kib) && kib >= 1 && kib <= MAX_BLOCK_KIB);
    blockField.setAttribute("aria-invalid", String(bad));
    return bad ? tr("Block size is a whole number of KiB from 1 to {n}.", { n: MAX_BLOCK_KIB }) : kib;
  }

  /** The recording's own fields, for a capture and a merge alike, or what is wrong with one. */
  function ownSettings(): Pick<Settings, "title" | "meta" | "level" | "blockKib"> | string {
    const [meta, blockKib] = [metaField(), blockKibOf()];
    faultAt = typeof meta === "string" ? metaBox : typeof blockKib === "string" ? blockField : null;
    if (typeof meta === "string") return meta;
    if (typeof blockKib === "string") return blockKib;
    return { title: titleField.value.trim() || null, meta, level: levelField.valueAsNumber, blockKib };
  }

  /** The form as the converter's settings, or what is wrong with it. */
  function settings(): Settings | string {
    faultAt = null;
    // First, so the field's mark is current whichever check below answers.
    blockKibOf();
    // In the table's order, which follows the rows' order in the view.
    const stored = taking.taken.filter((r) => !r.derive);
    const taken = stored.map((r): [string, string] => [r.key, taking.nameOf(r.key)]);
    const units = taking.units(stored, (r) => taking.nameOf(r.key));
    for (const r of taking.taken) {
      const without = r.derive && operands(r.derive).find((key) => !taking.row(key)!.take.checked);
      if (!without) continue;
      const { shown } = taking.called(without);
      return tr("{name} is worked out from {other}: take {other} too.", { name: taking.called(r.key).shown, other: shown });
    }
    const derived = taking.taken.flatMap((r) => (r.derive ? [renamed(r.derive, taking.nameOf(r.key), taking.nameOf)] : []));
    const problem = takenProblem(taken.length === 0 ? [] : [...taken, ...derived.map((d): [string, string] => [d.name, d.name])]);
    if (problem) return problem;
    const own = ownSettings();
    if (typeof own === "string") return own;
    return {
      ...DEFAULTS,
      ...own,
      channels: taken,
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
    taking.inert = storing.inert = corner.inert = true;
    starting(tr("Starting"));
    job(message, (m) => {
      switch (m.op) {
        case "start":
        case "step":
          advance(m, message.op === "merge");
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
          amiss({ of: stem, say: failed(m.message, message.op === "merge") });
          break;
      }
    }, unmade);
  }

  /** A conversion done: the capture's first is shaped next; a later one, made by Save, is saved. */
  function converted(made: Conversion): void {
    if (capture) return void still(showSaved(made.file, made.codes, made.seconds, null, carrying));
    capture = made;
    shapeCapture();
  }

  /** The capture converted again with a channel added or another unit, shown as it was, with the focus on
   * `next` where that is given. Undo's steps go on where `same`, its channels being the same. */
  async function convertedAgain(made: Conversion, { same = false, next }: { same?: boolean; next?: HTMLElement } = {}): Promise<void> {
    await editor?.settled();
    const { window, cursors, persistence } = shapedView!;
    const hidden = corner.view?.hiddenDecoders() ?? [];
    // A step may have put in it what it doesn't hold any more.
    const notes = editor?.holds || same ? (editor?.text ?? null) : null;
    const was = captureInfo?.contentId;
    capture = made;
    const token = opened;
    const info = await recordingInfo(registerFile(made.file, []));
    if (token !== opened) return;
    // What is on it stays the same capture's, whose id the added channel changes.
    captureNotes = notes === null ? null : new File([was && info.contentId ? notes.replaceAll(was, info.contentId) : notes], `${stem}.annotations.toml`);
    // That id is in the file's head, which no step changes.
    if (same) steps.goesOn();
    shapeCapture((view) => {
      view.setWindow(window.start, window.end);
      view.cursors = cursors;
      corner.view?.hideDecoders(hidden);
      view.persistence = persistence;
    }, next);
  }

  /** Adds a channel worked out from the table's, in the place of the one `instead` where that is given:
   * the capture is converted again with it, and shown as it was, the notes, decoders, moves and trims on
   * it kept. Answers why it can't be worked out, in the names typed. */
  async function addDerived(d: Derive, instead: string | null = null): Promise<string | null> {
    if (editor?.writing) return WRITING;
    const c = capture;
    if (!c || !shapedView) return of(MERGE_NOT_READY);
    const was = instead === null ? undefined : taking.row(instead);
    const added = taking.rows.flatMap((r) => (r !== was && r.derive) || []);
    const answer = await unitsOf([...added.map(byNames), renamed(d, d.name, taking.nameOf)], tr("Stopped before it was added."));
    if (typeof answer === "string") return answer;
    // Its name in the capture's conversion, where no channel has it. One changed keeps its own, by which
    // the notes and decoders on it go.
    let key = was?.key ?? d.name;
    for (let n = 2; !was && taking.row(key); n++) key = `${d.name} (${n})`;
    const row = taking.add({ ...d, name: key }, d.rule === "levels" ? null : answer.at(-1)!);
    if (key !== d.name) row.name.value = d.name;
    if (was) taking.swap(was, row);
    runAgain(c, [...added, row.derive!], () => (was ? taking.swap(row, was) : taking.drop(row)));
    return null;
  }

  /** `d`, worked out here, with the names typed. */
  const byNames = (d: Derive) => renamed(d, taking.nameOf(d.name), taking.nameOf);

  /** The unit that each of `derived`, by the names typed, comes out in but the digital ones, over the
   * channels in the units typed; or why one can't be worked out, `stopped` where nothing says. */
  const unitsOf = (derived: Derive[], stopped: string) =>
    new Promise<string[] | string>((done) =>
      job(
        { op: "derive", channels: taking.rows.filter((r) => !r.derive).map((r) => [taking.nameOf(r.key), r.typedUnit?.value.trim() ?? null]), derived },
        (m) => {
          if (m.op === "derived") done(m.units);
          else if (m.op === "failed") done(m.message);
          end();
        },
        () => done(stopped),
      ),
    );

  /** The units typed for the capture's own channels. */
  const unitsTyped = () => taking.units(taking.rows.filter((r) => !r.derive), (r) => r.key);

  /** Converts the capture `c` again with the units typed and the channels `derived`, and shows it as it was. */
  const runAgain = (c: Conversion, derived: Derive[], unmade: (() => void) | null, as?: Parameters<typeof convertedAgain>[1]) =>
    run({ ...c.settings, units: unitsTyped(), derived }, (made) => void still(convertedAgain(made, as)), unmade);

  /** Has the channels worked out from others show what Save writes, where a unit typed gives them other
   * values: a sensor's 100 mV is another number in it. Says why where one can't be worked out in it. */
  async function workOutAgain(): Promise<void> {
    const c = capture;
    if (!c || !making() || inputs.length > 0) return;
    const derived = taking.rows.flatMap((r) => r.derive ?? []);
    // The levels of a digital one are the same numbers in any unit.
    const from = new Set(derived.flatMap((d) => (d.rule === "levels" ? [] : operands(d))));
    const its = (units: readonly [string, string][]) => JSON.stringify(units.filter(([key]) => from.has(key)).sort());
    if (its(unitsTyped()) === its(c.settings.units)) return;
    if (editor?.writing) return say(WRITING);
    const why = await unitsOf(derived.map(byNames), "");
    if (typeof why === "string") return why ? say(why) : undefined;
    // Those removed stay in the file for Undo, unless one can't be worked out any more.
    const every = c.settings.derived;
    const same = every.length === derived.length || typeof (await unitsOf(every.map(byNames), "")) !== "string";
    // The reader may be in the next field already.
    const at = document.activeElement;
    const next = at instanceof HTMLElement && at.closest(".take-row") ? at : undefined;
    runAgain(c, same ? every : derived, null, { same, next });
  }

  /** Adds the digital channel `asked` for, or puts it in the place of the one `instead`. */
  const addDigital = ({ name, from, low, high }: DigitalAsk, instead: string | null) => {
    const d = { name, rule: "levels", from, low: levelGiven(low), high: levelGiven(high) } as const;
    return still(making() ? addDerived(d, instead) : rework({ add: [d], remove: instead === null ? [] : [instead] }));
  };

  /** The file of the recording shown, whole; null where it doesn't arrive, which the page says. */
  async function shownFile(): Promise<File | null> {
    if (!linked) return result ?? onStage?.file ?? null;
    const { src } = linked;
    if (came?.src !== src) {
      const file = await fetched(src, sentName());
      if (!file || linked?.src !== src) return null;
      came = { src, file };
    }
    return came.file;
  }
  /** The one fetched last. */
  let came: { src: string; file: File } | null = null;

  /** The converter's answer to `message`, its progress shown; null where it's stopped. */
  const made = (message: ToWorker, says: string) =>
    new Promise<FromWorker | null>((done) => {
      starting(says);
      job(message, (m) => {
        if (m.op === "start" || m.op === "step") return advance(m);
        undo = null;
        end();
        idle();
        done(m);
      }, () => done(null));
    });

  /** What puts the recording shown back as it stands now, its sidecar as last saved, with the view as
   * it is by then. */
  function comesBack(): () => void {
    const [of, stage, saved] = [linked, onStage, [result, resultHand] as const];
    const again = editor?.kept ?? undefined;
    return () => {
      const at = corner.view?.stands();
      if (of) {
        onStage = null;
        void open(of.src, of.annotations ?? null, local ? fileNameOf(new URL(of.src, location.href)) : of.src, true, undefined, null, null, null, { again }).then(() => at && corner.view?.stand(at));
        return;
      }
      openOne(stage!.file, stage!.sidecar, undefined, at, again);
      [result, resultHand] = saved;
    };
  }

  /** Writes the recording shown again, with channels worked out from its others added or taken out, or
   * one in the place of another, and opens it in its place, as the view stands: the reader's to save.
   * Answers why it can't be. */
  async function rework({ add = [], remove = [] }: { add?: readonly Derive[]; remove?: readonly string[] }): Promise<string | null> {
    if (editor?.writing) return WRITING;
    const token = opened;
    const STOPPED = tr("Stopped before it was done.");
    await editor?.settled();
    const from = await shownFile();
    if (!from || token !== opened) return STOPPED;
    const { gone } = editor?.agents ?? { gone: [] };
    const beside = linked ? linked.annotations != null : onStage!.sidecar.length > 0;
    const goes = beside || editor?.altered || gone.length > 0;
    const files = goes || remove.length > 0 ? await sidecarFiles() : null;
    const hand = Object.keys(files ?? {}).find((name) => /\.toml$/i.test(name));
    const was = hand === undefined ? "" : files![hand];
    // Save keeps the order of the rows by the channels' names, which holds none of them there.
    const now = await opensWithout(was, remove.filter((name) => !add.some((d) => d.name === name)));
    if (hand !== undefined) files![hand] = now;
    let file = from;
    if (goes || now !== was) {
      const m = files && (await made({ op: "bundle", file, files, without: gone }, tr("Putting its notes in")));
      if (m?.op !== "bundled") return m?.op === "failed" ? m.message : STOPPED;
      file = new File([from.slice(0, m.keep), m.tail], from.name);
    }
    const m = await made({ op: "work-out", file, ask: { name: from.name, add, remove, alone: false } }, tr("Reading the recording"));
    if (m?.op !== "worked-out") return m?.op === "failed" ? m.message : STOPPED;
    if (token !== opened) return STOPPED;
    const [back, at] = [reworked ?? comesBack(), corner.view?.stands() ?? null];
    // The row of a new one goes in the place of the one it's instead of, or under that of the first it's
    // worked out from, though the file lists the rows it opens with.
    const order = [...(at?.shown ?? [])];
    const place = order.indexOf(remove[0]);
    for (const d of add) {
      if (place >= 0) order[place] = d.name;
      else order.splice(order.indexOf(operands(d)[0]) + 1 || order.length, 0, d.name);
    }
    const shown = at && [...new Set([...at.view.shown, ...add.map((d) => d.name)])];
    openOne(new File([m.file], from.name), [], undefined, at && { ...at, view: { ...at.view, shown: shown!, order: add.length > 0 ? order : at.view.order } });
    reworked = back;
    return null;
  }

  /** The size of what was converted or merged, and how long that took; empty for a merge not made. */
  let tookSaid = "";
  /** How it stores each analog channel, in words. */
  let storedSaid = "";

  /** The first, with every channel though one is left out, or how much of it Save writes where a
   * channel taken is trimmed. */
  function showTook(): void {
    const v = shapedView;
    const channels = (merged?.mergedInfo ?? captureInfo)?.channels ?? [];
    const kept = taking.taken.flatMap((r) => {
      const c = r.derive ? undefined : channels.find((c) => c.name === r.key);
      return c ? [{ start: channelStart(c), end: c.end, moved: moveOf(c.name), keep: v?.shape[c.name]?.keep ?? null }] : [];
    });
    const whole = tookSaid && taking.taken.length < taking.rows.length ? tr("{facts}, with every channel", { facts: tookSaid }) : tookSaid;
    tookLine.textContent = (v && recordingTimebase && trimmed(kept, recordingTimebase)) || whole;
  }

  /** What the conversion found, for the recording's details. */
  function conversionFacts(file: File, codes: [string, number | null][], seconds: number, merge: string[] | null = null): void {
    tookSaid = took(file.size, seconds, merge !== null);
    storedSaid = merge ? "" : stored(codes);
    showTook();
  }

  /** The capture in the view, shaped by the table: moved, trimmed and reordered as it says. `then`
   * has the view before it draws, and `next` the focus after. */
  function shapeCapture(then?: (view: TickwaveView) => void, next: HTMLElement = save): void {
    const c = capture!;
    result = null;
    merging(false);
    onStage = { name: kind === "saleae" ? stem : files[0].name, file: c.file, sidecar: [], from: { kind, files, described: lastDescribed!, converted: c, added: [], removed: [] } };
    const notes = captureNotes;
    // Notes on the capture go into the recording saved, each moved with its channels.
    const movedBy: Sidecar["movedBy"] = (channels, measure) => shapedRows?.movedBy(channels, measure) ?? 0;
    const held = { held: true, written: notes !== null, movedBy };
    void open(registerFile(c.file, notes ? [notes] : []), null, c.file.name, false, (view) => {
      shapedView = view;
      view.shaping = true;
      then?.(view);
      void recordingInfo(view.getAttribute("src")!).then((info) => {
        recordingTimebase = info.timebase;
        captureInfo = info;
        // The table's moves and trims, its order and its names, from a shaping before.
        taking.rows.forEach(shapeRow);
        giveRows();
        steps.begins("setup");
        // A merge taken apart leaves the units typed in it.
        void workOutAgain();
      });
      view.addEventListener("tickwave-shape", (e) => {
        const d = (e as CustomEvent<{ shape: Record<string, ChannelShape>; channels: string[] }>).detail;
        fillShape(d.shape, d.channels);
        editor?.shaped();
        steps.changes("setup");
      });
      conversionFacts(c.file, c.codes, c.seconds);
      return next;
    }, null, null, notes, held);
  }

  /** Channel `name`'s move in the view shaping it: its offset and its group's alignment. */
  function moveOf(name: string): number {
    const v = shapedView;
    if (!v) return 0;
    const group = v.groups.find((g) => g.channels.includes(name));
    return (v.shape[name]?.offset ?? 0) + (group ? (v.aligns[group.name] ?? 0) : 0);
  }

  /** What the capture's hand-written file has that goes along into the recording Save writes: by each
   * channel Save keeps, its new name, its move and its kept span, on the capture's axis. */
  interface Carrying {
    notes: readonly Note[];
    tables: readonly Analysis[];
    laid: readonly DeclaredPersistence[];
    roles: readonly Role[];
    overlays: readonly DeclaredOverlay[];
    expected: Editor["expected"];
    channels: ReadonlyMap<string, Kept>;
    from: Axis;
  }
  let carrying: Carrying | null = null;

  /** The window the view stood on when Save was pressed, for the recording it writes to open so, on
   * the axis it's on: a merge's first recording's where its alignment puts it. */
  let standing: Omit<Standing, "shown"> | null = null;
  /** The channels that recording opens without, by their names in it. */
  let hiding: string[] = [];

  /** The window the view shaping the capture or the merge stands on. Null for all of what it opened:
   * a channel moved past the end of that doesn't make it a window. */
  async function stands(): Promise<typeof standing> {
    const view = here.querySelector<TickwaveView>("tickwave-view");
    if (!view) return null;
    const { start, end } = view.window;
    const first = view.groups[0]?.name;
    const lie = { align: view.aligns[first] ?? 0, stretch: view.clocks[first]?.stretch ?? ALIKE };
    const from = axisOf(await recordingInfo(view.getAttribute("src")!));
    const window: Standing["window"] = start <= 0 && end >= from.length ? null : [Math.round(start), Math.round(end)];
    return { window, from: { ...from, origin: placeOf(lie, from.origin) }, hidden: corner.view?.hiddenDecoders() ?? [] };
  }

  /** What the saved recording carries of what the capture's sidecar holds, as Save starts. Null where
   * it holds nothing. */
  function carryingAt(chosen: Settings): Carrying | null {
    const text = editor?.text ?? null;
    // Not read yet, as just after Shape again: the notes kept from the last Save stay.
    if (text !== null) captureNotes = editor?.holds ? new File([text], `${stem}.annotations.toml`) : null;
    const info = captureInfo;
    if (!editor?.holds || !info || !shapedView) return null;
    const shape = shapedView.shape;
    const channels = new Map<string, Kept>();
    for (const [source, name] of chosen.channels) {
      const c = info.channels.find((c) => c.name === source);
      if (!c) continue;
      const keep = shape[source]?.keep;
      channels.set(source, { name, moved: moveOf(source), from: keep?.from ?? channelStart(c), to: keep?.to ?? c.end });
    }
    // A channel worked out here lies where the first it's worked out from does.
    const added = new Map(taking.taken.flatMap((r) => r.derive ?? []).map((d) => [d.name, d]));
    const stored = (key: string): string => (added.has(key) ? stored(operands(added.get(key)!)[0]) : key);
    for (const key of added.keys()) {
      const on = channels.get(stored(key));
      if (on) channels.set(key, { ...on, name: taking.nameOf(key) });
    }
    const e = editor;
    return { notes: e.notes(), tables: e.tables(), laid: e.laid(), roles: e.roles(), overlays: e.overlays(), expected: e.expected, channels, from: axisOf(info) };
  }

  /** What the page has on the recording shown, for a merge to take along: null for nothing, and
   * undefined where the reader goes back to a note they're writing, which can't come. */
  async function heldHere(): Promise<Held | null | undefined> {
    const [e, token] = [editor, opened];
    if (!onStage) return null;
    // Without notes it has its channels alone.
    const bare: Held | null = reworked && { text: "", gone: [], hidden: [], files: onStage.sidecar, unsaved: null, altered: false, reworked };
    if (!e) return bare;
    if (e.writing && !confirm(tr("The note you're writing isn't finished, so it can't come along. Add another recording and lose it?"))) return undefined;
    await e.settled();
    if (e.text === null && (onStage.sidecar.length > 0 || corner.info?.bundled === true)) await e.read();
    if (token !== opened) return undefined;
    if (onStage.from) captureNotes = e.holds ? new File([e.text!], `${stem}.annotations.toml`) : null;
    const { text, unsaved, altered } = e;
    const [gone, hidden] = [[...e.agents.gone], corner.view?.hiddenDecoders() ?? []];
    if (text === null || (!e.holds && gone.length === 0 && !altered)) return bare;
    const hand = hidden.length === 0 && !text.includes("hidden_decoders") ? text : await edited(text, { op: "view", hidden_decoders: hidden });
    const files = [new File([hand], e.name), ...(await insideWith(text, gone))];
    return token === opened ? { text, gone, hidden, files, unsaved, altered, reworked } : undefined;
  }

  /** Saves the recording `written` with the notes and decoders `from` in it, and shows it as a
   * recording opened: annotations can be edited on it. Where they can't go in it, says why and stays on
   * the capture or the merge. The merge's own notes, `merge`, say what it left out or renamed. */
  async function showSaved(written: File, codes: [string, number | null][], seconds: number, merge: string[] | null = null, from: Carrying | null = null): Promise<void> {
    const token = opened;
    carrying = null;
    const made = new File([written], `${corner.named}.tickwave`);
    let file = made;
    let holds: Awaited<ReturnType<typeof savedWith>>;
    try {
      holds = await savedWith(made, from);
    } catch (e) {
      if (token === opened) say(tr("{file} couldn't be saved with what's on it: {why}", { file: made.name, why: e instanceof Error ? e.message : String(e) }));
      return;
    }
    if (token !== opened) return;
    const { hand, said } = holds;
    // The persistence view that shows goes on showing, where the recording has it.
    const shown = shapedView?.getAttribute("persistence");
    if (hand) {
      const whole = await bundled(made, { [hand.name]: hand.text });
      if (whole === null || token !== opened) return;
      file = whole;
    }
    download(file.name, file);
    settled = setNow();
    [result, resultHand] = [file, hand?.text ?? null];
    onStage = { name: file.name, file, sidecar: [], from: null };
    await open(registerFile(file, []), null, file.name, false, () => {
      conversionFacts(file, codes, seconds, merge);
      const told = [merge && mergeReport(merge), said].filter(Boolean).join(" ");
      if (told) report.say(told);
      corner.state(tr("Saved"), tr("Downloaded {file}", { file: file.name }));
      return byId("name");
    }, null, null, null, {}, holds.laid.includes(shown ?? "") ? shown : null);
  }

  /** The hand-written file for the sidecar of `made`, the recording Save wrote, with what goes along
   * from a capture, `from`, and opening it as the view stood; none where that adds nothing. What Save
   * says of them, and the ids of its persistence views. */
  async function savedWith(made: File, from: Carrying | null): Promise<{ hand: { name: string; text: string } | null; said: string | null; laid: readonly string[] }> {
    const [at, hides] = [standing, hiding];
    const src = registerFile(made, []);
    const info = await recordingInfo(src);
    const id = info.contentId;
    if (!id) throw new Error(tr("the recording states no content id for a sidecar to pin"));
    // A merge bundles what came along with its recordings already.
    const own = info.bundled === true ? await bundledSidecar(src) : null;
    const to = axisOf(info);
    const c = from && carry(from.notes, from.tables, { ...from, to });
    const rows = carriedRows(from?.overlays ?? [], (channel) => from?.channels.get(channel)?.name);
    const names = info.channels.map((ch) => ch.name);
    const hidden = own ? ((await readSidecar(src, own.text, null)).view?.hidden_decoders ?? []) : (at?.hidden.filter((id) => c?.decode.some((d) => d.id === id)) ?? []);
    const opens = opening({ window: null, from: to, ...at, shown: names.filter((n) => !hides.includes(n)), hidden }, to, names);
    const expects = from !== null && Object.values(from.expected).some((list) => list.length > 0);
    const said = [c && carriedText(c), opens.said, expects && tr("It keeps which errors you expect.")].filter(Boolean).join(" ") || null;
    const views = from?.laid ?? [];
    const noted = (c?.fields.length ?? 0) + (c?.decode.length ?? 0) + rows.length > 0;
    if (!noted && !opens.view && !expects && views.length === 0) return { hand: null, said, laid: [] };
    const name = own?.name ?? `${made.name.replace(/\.tickwave$/i, "")}.annotations.toml`;
    const edits: Edit[] = own ? [] : [{ op: "start", recording: made.name, recording_id: id }];
    if (from) edits.push(...from.roles.map(declaring));
    if (c) edits.push(...c.fields.map((fields, index): Edit => ({ op: "insert", index, fields })));
    if (c && c.decode.length > 0) edits.push({ op: "decode", tables: c.decode });
    edits.push(...rows.map((row): Edit => ({ op: "overlay", ...row })));
    if (opens.view || expects) edits.push({ op: "view", ...opens.view, ...(expects && from.expected) });
    const hand = await edited(own?.text ?? "", ...edits);
    if (!from || views.length === 0) return { hand: { name, text: hand }, said, laid: [] };
    const notes = new Set(c!.fields.map((n) => n.id));
    const kept = await laidInto(src, hand, views, { channels: new Map([...from.channels].map(([was, { name }]) => [was, name])), decoders: c!.decode.map((d) => d.id), notes, from: from.from, to });
    const holds = noted || opens.view !== null || expects || kept.laid.length > 0;
    return { hand: holds ? { name, text: kept.text } : null, said: [said, kept.said].filter(Boolean).join(" "), laid: kept.laid };
  }

  /** `hand`, the hand-written file of the recording `src` that Save made, with the persistence views
   * `views` that go along, `on` what the recording has beside them. As it was where it can't have them,
   * which Save then says. */
  async function laidInto(src: string, hand: string, views: readonly DeclaredPersistence[], on: Parameters<typeof carriedLaid>[1]): Promise<{ text: string; said: string; laid: readonly string[] }> {
    try {
      const { tables, said } = await carriedLaid(views, on, hand);
      const text = tables ? await edited(hand, { op: "persistence", tables }) : hand;
      return { text, said, laid: (await readSidecar(src, text, null)).persistences.map((t) => t.id) };
    } catch (e) {
      return { text: hand, said: tr("The persistence views couldn't be kept: {why}", { why: e instanceof Error ? e.message : String(e) }), laid: [] };
    }
  }

  /** What the capture took of a recording's setup, under its facts; empty for nothing. */
  function saySetup(said: string): void {
    setupSaid.textContent = said;
    setupSaid.hidden = said === "";
  }

  /** The setup of the recording among `files`, with its sidecar's files where they are there too, else
   * the sidecar it bundles. */
  async function readSetup(files: readonly File[]): Promise<Setup> {
    const recording = files.find((f) => RECORDING.test(f.name));
    if (!recording) throw new Error(tr("Choose a .tickwave recording to take the setup of."));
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
      channels: info.channels.flatMap((c) => (c.kind === "unavailable" || workedFrom(c) ? [] : [{ name: c.name, sourceName: c.sourceName ?? c.name, unit: c.kind === "analog" ? c.unit : null }])),
      shown: sidecar?.view?.channels ?? null,
      decoders: sidecar?.analyses ?? [],
      hidden: sidecar?.view?.hidden_decoders ?? [],
    };
  }

  /** The capture shaped takes the names, units, order, hidden channels and decoders of the recording
   * among `files`: into its table, its view and its notes. It leaves out what that one doesn't have. */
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
    const taken = takeSetup(
      setup,
      channels.map((c) => ({ source: c.name, name: taking.nameOf(c.name), analog: c.analog })),
    );
    if ("refused" in taken) {
      say(taken.refused);
      return;
    }
    await steps.as(said("names and decoders taken"), async () => {
      takeUp(taken);
      if (taken.decoders.length === 0) return;
      // Undo hides again what the reader had hidden.
      steps.changes("rows");
      corner.view?.hideDecoders(taken.hidden);
      await editor?.decode(taken.decoders);
    });
    void workOutAgain();
  }

  /** The table as `taken` has it. */
  function takeUp(taken: SetupTaken): void {
    for (const { source, given } of taken.rows) {
      const row = taking.row(source)!;
      if (given) row.name.value = given.name === source ? "" : given.name;
      if (row.typedUnit && given?.unit) row.typedUnit.value = given.unit;
    }
    taking.order(taken.rows.map((r) => r.source));
    taking.only(new Set(taken.rows.flatMap((r) => (r.given ? [r.source] : []))));
    setupHides = new Set(taken.rows.flatMap((r) => (r.given?.hidden ? [r.source] : [])));
    showTaken();
    showNames();
    saySetup(taken.said);
    steps.changes("setup");
  }

  const setupFiles = byId<HTMLInputElement>("setup-files");
  chosen(setupFiles, (files) => files.length > 0 && void useSetup(files));

  const notesFiles = byId<HTMLInputElement>("notes-files");
  chosen(notesFiles, (files) => {
    if (files.length === 0 || !onStage) return;
    if (files.some((f) => /\.toml$/i.test(f.name))) void take([onStage.file, ...files], null, tr("Open others and lose them?"));
    else say(of(NO_HAND));
  });

  /** The table's settings with the view's moves and trims, as the converter's times, by name. */
  function shapedSettings(): Settings | string {
    const chosen = settings();
    if (typeof chosen === "string") return chosen;
    const tb = recordingTimebase;
    const shape = shapedView?.shape ?? {};
    const named = new Map(chosen.channels);
    // A digital channel made from an analog one moves with it as Save writes it, but is cut by its own name.
    const made = new Map(taking.taken.flatMap(({ key, derive }) => (derive?.rule === "levels" ? [[key, taking.nameOf(key)]] : [])));
    const offsets: [string, string][] = [];
    const keeps: [string, string | null, string | null][] = [];
    for (const [source, s] of Object.entries(shape)) {
      const [name, cut] = [named.get(source), named.get(source) ?? made.get(source)];
      if (!cut || !tb) continue;
      if (name && s.offset !== 0) offsets.push([name, settingTime(s.offset, tb)]);
      if (s.keep) keeps.push([cut, settingTime(s.keep.from, tb), settingTime(s.keep.to, tb)]);
    }
    const keepsBeginS = keeps.length > 0 ? (captureInfo?.sources?.[0]?.begin_s ?? null) : null;
    return { ...chosen, offsets, keeps, keepsBeginS };
  }

  // Merging -------------------------------------------------------------------------------------

  /** The fields for how it's stored, and the line under the rows, of one capture or of a merge. */
  function merging(on: boolean): void {
    mergeNote.hidden = !on;
    if (on) rateRow.hidden = rateMissing.hidden = true;
  }

  /** `file` as a recording a merge takes, named `name`, or `name (2)` where another has that name. */
  async function inputOf(name: string, file: File, sidecar: File[], from: FromCapture | null, held: Held | null = null): Promise<Input> {
    const src = registerFile(file, sidecar);
    const info = await recordingInfo(src);
    return { name: inputName(name, inputs.map((i) => i.name)), stem: file.name.replace(RECORDING, ""), file, sidecar, src, info, from, held };
  }

  /** Files added to merge with what the stage shows: a recording joins as it is, with its
   * sidecar's files, and a capture converts whole first. */
  const add = (list: File[], folder: string | null) => still(addTo(list, folder));
  async function addTo(list: File[], folder: string | null): Promise<void> {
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
    clear();
    const before = inputs;
    const giveUp = (lead: string) => {
      inputs = before;
      say(lead);
    };
    try {
      const held = inputs.length === 0 ? await heldHere() : null;
      if (held === undefined) return;
      const saved = taking.fields(recordingTimebase);
      if (inputs.length === 0) {
        if (!onStage) return;
        // A digital one has a row of its own in the merge's table.
        const derived = onStage.from?.converted.settings.derived ?? [];
        const added = derived.flatMap(({ name, rule }): FromCapture["added"] => {
          const as = taking.row(name)?.take.checked ? taking.nameOf(name) : null;
          return rule === "levels" || as === name ? [] : [[name, as]];
        });
        const removed = derived.flatMap(({ name }) => (taking.row(name) ? [] : [name]));
        inputs = [await inputOf(onStage.name, onStage.file, onStage.sidecar, onStage.from && { ...onStage.from, added, removed }, held)];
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
  function convertToAdd(list: File[], c: CaptureFiles, saved: Fields, before: Input[]): void {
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
        const joining = inputOf(name, file, [], { kind: k, files: fs, described, converted, added: [], removed: [] }).then(
          (i) => {
            inputs = [...inputs, i];
            return showMerge(saved, before);
          },
          (e) => giveUp(addedUnopened(name, e instanceof Error ? e.message : String(e))),
        );
        void still(joining);
      });
    });
  }

  /** The merged recording's name, without .tickwave. */
  const mergedStem = () => mergedName(inputs.map((i) => i.stem));

  /** Recording `i` as a merge takes it, whole and where it lies. */
  const wholly = (i: Input): MergeInput => ({ file: i.file, stem: i.stem, align: null, stretch: null, channels: [], derived: [], sidecar: i.held?.files ?? i.sidecar });

  /** The notes that come along with the recordings, for the preview to show, while the page says what
   * all comes. Null where none of them has a sidecar. */
  function comingAlong(): Promise<PreviewNotes | null> | null {
    along.abort();
    const { signal } = (along = new AbortController());
    mergeNote.textContent = "";
    const takes = inputs.map(wholly);
    if (!inputs.some((i, k) => i.info.bundled === true || takes[k].sidecar.length > 0)) return null;
    mergeNote.textContent = tr("Reading what comes along.");
    const settings: MergeSettings = { stem: mergedStem(), title: null, meta: [], level: 1, blockKib: DEFAULTS.blockKib, units: [], offsets: [], keeps: [] };
    return converting("tickwave notes", signal, (ask) => ask({ op: "alongside", inputs: takes, settings, names: inputs.map((i) => i.name) }, "alongside")).then(
      ({ file, says, loose }) => {
        mergeNote.textContent = says;
        return says === "" ? null : { src: registerFile(new File([file], "notes.tickwave"), []), loose };
      },
      (e) => {
        if (!signal.aborted) mergeNote.textContent = tr("What comes along couldn't be read: {why}.", { why: e instanceof Error ? e.message : String(e) });
        return null;
      },
    );
  }

  /** The recordings being merged, on one time axis in the view, which shapes them, and the table
   * that follows it. Where they can't share an axis, the page goes back to `before`. */
  async function showMerge(saved = taking.fields(recordingTimebase), before: Input[] = inputs): Promise<void> {
    let preview: { src: string; merged: MergedSource };
    try {
      preview = await previewMerge(inputs.map((i) => ({ src: i.src, stem: i.stem })), comingAlong());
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
    taking.restore(saved);
    corner.call(mergedStem(), false);
    void open(preview.src, null, inputs.map((i) => i.name).join(" + "), false, (view) => {
      shapedView = view;
      recordingTimebase = info.timebase;
      view.groups = inputs.map((input, k) => ({ name: input.name, channels: info.channels.filter((_, i) => m.origin(i).input === k).map((c) => c.name) }));
      view.shaping = true;
      taking.rows.forEach(shapeRow);
      taking.heads.forEach(alignRow);
      const clocks = taking.clocks(saved, info.timebase);
      view.clocks = clocks;
      taking.fillClocks(clocks);
      taking.fillMets(saved, info.timebase);
      giveRows();
      steps.begins("setup");
      view.addEventListener("tickwave-shape", (e) => {
        const d = (e as CustomEvent<{ shape: Record<string, ChannelShape>; aligns: Record<string, number>; clocks: Record<string, GroupClock>; channels: string[] }>).detail;
        fillShape(d.shape, d.channels);
        taking.fillAligns(d.aligns, info.timebase);
        taking.fillClocks(d.clocks);
        steps.changes("setup");
      });
      // Nothing can be written on the preview, whose decoders couldn't run either.
      editor?.close();
      editor = null;
      tookSaid = storedSaid = "";
      showTook();
      return save;
    });
  }

  /** The table for a merge: each recording's head, then its channels' rows. A derived channel
   * comes with its operands, and has no row. */
  function mergeTable(info: RecordingInfo, m: MergedSource): void {
    merging(true);
    saySetup("");
    sourceFacts.textContent = `${mergingHeading(inputs.length)}. ${mergingFacts(inputs.map((i) => ({ name: i.name, timebase: i.info.timebase, step: readingStep(i.info) })))}`;
    const skipped = inputs.flatMap((i) => skippedIn(i.from?.described.skipped.map((s) => [s.name, s.reason] as const) ?? [], i.name));
    sayBeside(skipped, inputs.flatMap((i) => notesIn(i.from?.described.notes ?? [], i.name)));
    const table = info.channels.flatMap((c, i): Taken[] => {
      if (c.kind === "analog" && c.derived) return [];
      const o = m.origin(i);
      const from = inputs[o.input];
      const own = from.info.channels[o.channel].name;
      if (from.from?.removed.includes(own)) return [];
      const unit = c.kind === "analog" ? c.unit : null;
      return [{ key: c.name, own, input: o.input, analog: c.kind === "analog", unit, about: recordingAbout(c.kind === "analog", unit) }];
    });
    taking.put(table.sort((a, b) => a.input - b.input), inputs.map((i) => i.name));
  }

  /** A recording's alignment, from its head's field, on the view. */
  function alignRow(head: Head): void {
    const [v, tb] = [shapedView, recordingTimebase];
    if (!v || !tb) return;
    const ticks = ticksIn(head.align, tb);
    if (Number.isNaN(ticks)) {
      say(badTime(head.name));
      return;
    }
    clear();
    v.aligns = { [head.name]: ticks ?? 0 };
    taking.fillAligns({ [head.name]: ticks ?? 0 }, tb);
  }

  /** Takes recording `k` out of the merge. With one left, the page shapes or shows it alone, with what
   * was on it. */
  function removeInput(k: number): void {
    if (inputs[k].held && !leaveEdits(tr("Take {name} out and lose them?", { name: inputs[k].name }))) return;
    const saved = taking.fields(recordingTimebase);
    inputs = inputs.filter((_, i) => i !== k);
    if (inputs.length >= 2) {
      void showMerge(saved);
      return;
    }
    const [last] = inputs;
    const { held } = last;
    inputs = [];
    merged = null;
    if (last.from) {
      // The notes kept are the first capture's, whichever stays.
      if (last.from.converted !== capture) captureNotes = null;
      ({ kind, files, described: lastDescribed, converted: capture } = last.from);
      stem = last.stem;
      show(last.from.described, false);
      for (const d of last.from.converted.settings.derived) {
        if (last.from.removed.includes(d.name)) continue;
        const c = last.info.channels.find((c) => c.name === d.name);
        taking.add(d, d.rule === "levels" ? null : c?.kind === "analog" ? c.unit : "");
      }
      taking.restore(saved);
      for (const [own, name] of last.from.added) {
        const row = taking.row(own);
        if (!row) continue;
        if (name === null) row.take.checked = false;
        else row.name.value = name;
      }
      shapeCapture(() => held && corner.view?.hideDecoders(held.hidden));
    } else {
      taking.put([]);
      onStage = { name: last.name, file: last.file, sidecar: last.sidecar, from: null };
      const again = held?.unsaved || held?.altered ? { text: held.text, gone: held.gone } : undefined;
      void open(last.src, null, last.name, false, (view) => (held && corner.view?.hideDecoders(held.hidden), view), null, null, last.sidecar.find((f) => /\.toml$/i.test(f.name)) ?? null, { again });
      reworked = held?.reworked ?? null;
    }
  }

  /** The table and the view as the merge's settings, or what is wrong with them. */
  function mergeSettings(): { inputs: MergeInput[]; settings: MergeSettings } | string {
    faultAt = null;
    // First, so the field's mark is current whichever check below answers.
    blockKibOf();
    const v = shapedView;
    const tb = recordingTimebase;
    const m = merged;
    if (!v || !tb || !m) return of(MERGE_NOT_READY);
    const shape = v.shape;
    const [aligns, clocks] = [v.aligns, v.clocks];
    const info = m.mergedInfo;
    const table: MergingRow[] = taking.rows.map((r) => {
      const i = info.channels.findIndex((c) => c.name === r.key);
      const source = i >= 0 ? info.sources?.[info.channels[i].source ?? 0] : undefined;
      const s = shape[r.key];
      return {
        key: r.key,
        input: r.input,
        own: r.own,
        unit: r.analog ? (r.unit ?? "") : null,
        source: source ? { timebase: { num: source.timebase[0], den: source.timebase[1] }, step: readingStep(info, [i]) } : null,
        take: r.take.checked,
        name: taking.nameOf(r.key),
        typedUnit: r.typedUnit?.value ?? "",
        offset: s?.offset ?? 0,
        keep: s?.keep ?? null,
      };
    });
    const chosen = mergeChoice(inputs.map((i, k) => ({ name: i.name, timebase: i.info.timebase, q: m.ratios[k], align: aligns[i.name] ?? 0, stretch: clocks[i.name]?.stretch })), tb, table);
    if (typeof chosen === "string") return chosen;
    const own = ownSettings();
    if (typeof own === "string") return own;
    const out: MergeInput[] = inputs.map((i, k) => ({ ...wholly(i), ...chosen.inputs[k], derived: i.from?.added ?? [] }));
    const { units, offsets, keeps } = chosen;
    return { inputs: out, settings: { stem: corner.named, ...own, units, offsets, keeps } };
  }

  /** Merges the inputs as `chosen` says, and saves the merge. */
  function runMerge(chosen: { inputs: MergeInput[]; settings: MergeSettings }): void {
    work({ op: "merge", ...chosen, names: inputs.map((i) => i.name) }, (done) => {
      if (done.op !== "merged") return;
      void still(showSaved(new File([done.file], `${corner.named}.tickwave`), [], done.seconds, done.report));
    });
  }

  // Save -----------------------------------------------------------------------------------------

  /** The page shapes a capture or a merge, which Save converts or merges first. */
  const making = () => shapedView !== null && result === null;
  /** What Save says it saves of a recording's sidecar, by where that goes. */
  function savesSidecar(): string {
    if (linked && saveTo) return tr("Save the notes, the decoders, the persistence views and how it opens to {file}, beside the recording", { file: editor?.name ?? "" });
    if (linked) return tr("Save the notes, the decoders, the persistence views and how it opens as {file}", { file: editor?.name ?? "" });
    return tr("Save the notes, the decoders, the persistence views and how it opens in {file}", { file: onStage?.name ?? "" });
  }
  /** The same of the entry that saves how it opens. */
  function savesView(): string {
    if (linked && saveTo) return tr("The window, the rows' order and what is hidden, to {file}, beside the recording", { file: editor?.name ?? "" });
    if (linked) return tr("The window, the rows' order and what is hidden, as {file}", { file: editor?.name ?? "" });
    return tr("The window, the rows' order and what is hidden, in {file}", { file: onStage?.name ?? "" });
  }
  /** Has Save stand by the name while there is something to save. */
  function showUnsaved(): void {
    const shaped = making();
    const says = shaped
      ? tr("Save {file}", { file: `${corner.named}.tickwave` })
      : reworked
        ? tr("Save {file} with its channels, its notes and how it opens", { file: onStage?.name ?? "" })
        : savesSidecar();
    corner.unsaved(shaped || reworked !== null || (editor?.differs ?? false), says, shaped);
    corner.follow();
  }

  const corner = new RecordingCorner({
    file: () => sentName(),
    link() {
      if (!linked || local) return { none: tr("Files from this computer can't be shared by link.") };
      const more = editor?.added ?? null;
      return { href: linkHere(), says: more ? STAY[more]() : "", whole: more === null };
    },
    goes: () => (here.querySelector<TickwaveView>("tickwave-view")?.recipe ? { says: tr("Its decoders go along"), whole: true } : { says: tr("No notes in it yet"), whole: false }),
    send,
    whole,
    entries,
    rows: {
      entries: (opener) => [
        worksOut() ? { label: tr("A channel worked out from others…"), title: tr("A current, a power, a difference or a digital channel"), icon: "worked", run: () => workedOut.show(opener) } as const : null,
        joins ? { label: tr("Add a recording to this one…"), title: tr("On one time axis. You can drop it on the recording too."), icon: "join", run: () => addFiles.click() } as const : null,
        joins ? { label: tr("Add a Logic 2 export to this one…"), title: tr("Its folder, on one time axis. You can drop it on the recording too."), icon: "join", run: () => addFolder.click() } as const : null,
      ].filter((e) => e !== null),
      shut: () => workedOut.open && (workedOut.shut(), true),
      remove(name) {
        const c = making() ? undefined : corner.info?.channels.find((c) => c.name === name);
        if (!c || !workedFrom(c)) return null;
        return () => void still(rework({ remove: [name] })).then((why) => why && say(tr("{name} can't be taken out: {why}", { name, why })));
      },
      digital: () => (making() && inputs.length >= 2 ? null : { names, add: addDigital }),
    },
    saving: () => [
      { label: tr("Discard the changes"), run: () => void discard() },
      // On their own they would name a recording that no file is yet.
      ...((linked && !saveTo) || reworked ? [] : [onTheirOwn]),
      // By its address, or served by `tickwave open`, Save writes no file that has them.
      ...(linked ? [] : [corner.agents, corner.decodes]).filter((i) => i !== null),
    ],
    named: showUnsaved,
    arranges: () => steps.changes("rows"),
    undo: () => steps,
    turn(forth) {
      // What takes the recording's place wouldn't have it, nor a capture not drawn yet.
      if (!stage.hidden && !start.shown && !replacing && stills === 0 && (!making() || setupNow())) void steps.turn(forth);
    },
    details: () => [...(tookSaid ? [[tr("Written"), tookSaid] as const] : []), ...(storedSaid ? [[tr("Stored"), storedSaid] as const] : [])],
  });
  const steps = new Undo({
    editor: () => editor,
    view: () => corner.view,
    setup: setupNow,
    setUp,
    movedBy: moveOf,
    channel: (name) => (making() ? taking.called(name) : new Names(corner.info).of(name)).shown,
    decoder: ({ label, decoder, version }) => label ?? corner.view?.decoderName(decoder, version) ?? decoder,
    refused: say,
    changed: () => corner.undoes(),
  });
  const onTheirOwn = { label: tr("Save the notes and decoders on their own…"), title: tr("In a sidecar's file, with how the recording opens"), run: () => void editor?.download(opens()) };
  /** How the recording is to open once it's saved, where that isn't how it does. A capture or a merge
   * has none to change: what Save makes of it opens as the view stands. */
  const opens = () => (making() ? null : corner.opens);

  /** The names that the channels have. */
  const names = () => (making() ? taking.rows.map((r) => taking.nameOf(r.key)) : (corner.info?.channels.map((c) => c.name) ?? []));
  const workedOut = new WorkedOut(byId("derive"), {
    choices: (make) => (making() ? captureChoices(taking, make) : corner.info ? recordingChoices(corner.info, make) : []),
    names,
    pictures: () => corner.view?.pictures ?? null,
    async trial(d) {
      if (making()) return capture && { op: "convert", kind, files, settings: alone(d, taking, capture.settings) };
      const file = await shownFile();
      return file && { op: "work-out", file, ask: { name: "trial.tickwave", add: [d], remove: [], alone: true } };
    },
    add: (d) => still(making() ? addDerived(d) : rework({ add: [d] })),
    digital: (from) => corner.view?.digital(from),
  });
  /** Whether there is a channel to work another out from: a merge being made has none to add one to. */
  const worksOut = () => (making() ? inputs.length < 2 && channels.some((c) => c.analog) : corner.info !== null && recordingChoices(corner.info, "digital").length > 0);

  /** What the page can do with the recording, as it stands. */
  function entries(): (Entry | null)[] {
    const [shaped, merging] = [making(), inputs.length >= 2];
    const [noted, listed] = [editor !== null && corner.notes !== "0", !list.hidden];
    const apart = noted && !shaped && !editor?.differs && !reworked;
    // Where the notes have no other place than a file of their own, saving that is saving this.
    const otherwise = editor !== null && !editor.differs && !reworked && !(apart && linked && !saveTo) && opens() !== null;
    return [
      local ? null : { label: tr("Open another…"), icon: "file", run: () => start.show() },
      onStage && !shaped && !merging ? { label: tr("Open annotations from a file…"), title: tr("In place of the notes and decoders shown"), icon: "notes", run: () => notesFiles.click() } : null,
      // On a phone the box over the rows has no place.
      shaped && matchMedia("(max-width: 640px)").matches ? { label: taking.taken.length < taking.rows.length ? tr("Take every channel") : tr("Take none of the channels"), icon: "order", shows: taking.kept, run: () => (taking.every(), steps.changed("setup")) } : null,
      shaped && !merging ? { label: tr("Take names and decoders from a recording…"), icon: "copy", run: () => setupFiles.click() } : null,
      result && (capture || merging) ? { label: tr("Shape again"), icon: "cut", run: shapeAgain } : null,
      otherwise ? { label: tr("Save how it opens"), title: savesView(), icon: "save", run: () => save.click() } : null,
      apart ? { ...onTheirOwn, icon: "save" } : null,
      noted ? { id: "edit", label: listed ? tr("Put the file's notes away") : tr("Order the notes in the file"), icon: "notes", on: listed, run: () => void showList(!listed) } : null,
    ];
  }

  /** The notes and decoders back as they were last saved. */
  async function discard(): Promise<void> {
    if (!editor || !leaveEdits(tr("Discard the changes and lose them?"))) return;
    if (reworked) return reworked();
    const { discard } = editor;
    await steps.as(said("changes discarded"), discard);
  }

  /** The sidecar's files by name, to bundle: the editor's hand-written file, or the one beside the
   * recording, and the generator files beside it. Null where there is none. */
  async function sidecarFiles(): Promise<Record<string, string> | null> {
    const files: Record<string, string> = {};
    const text = editor ? await editor.read() : null;
    const beside = linked && editor && text !== null ? (await corner.view?.included(editor.name, text)) ?? [] : (onStage?.sidecar ?? []);
    const hand = beside.find((f) => /\.toml$/i.test(f.name));
    if (text !== null && editor) files[editor.name] = text;
    else if (hand) files[hand.name] = await hand.text();
    else return null;
    for (const f of beside) if (!/\.toml$/i.test(f.name)) files[f.name] = await f.text();
    return files;
  }

  /** The files that `hand`, the text of the sidecar of the recording shown, includes, without the
   * notes that stay out, `out`. */
  async function insideWith(hand: string, out: readonly string[] = without()): Promise<File[]> {
    const gone = new Set(out);
    const files = (await corner.view?.included(editor!.name, hand)) ?? [];
    return Promise.all(files.map(async (f) => new File([leaving(await f.text(), gone)], f.name)));
  }

  /** The generators' notes that stay out of what Save and Send write. */
  const without = (of = editor) => (of ? [...of.agents.gone, ...(corner.agentsToo ? [] : of.agents.left)] : []);

  /** The recording on the page with its sidecar, as they stand. */
  async function whole(): Promise<Bundle | null> {
    await editor?.settled();
    const file = result ?? (linked ? await fetched(linked.src, sentName()) : onStage?.file);
    const files = file ? await sidecarFiles() : null;
    return file && files ? { op: "bundle", file, files, without: without() } : null;
  }

  /** `file` with `files`, its sidecar's, bundled in it, under its own name: a bundle is a recording.
   * The generators' notes `left` stay out. Null where it can't be, which the page then says. */
  function bundled(file: File, files: Record<string, string>, left: readonly string[] = []): Promise<File | null> {
    return new Promise((done) =>
      job(corner.decoded.asked({ op: "bundle", file, files, without: left }), (m) => {
        if (corner.decoded.hears(m)) corner.state(corner.decoded.says);
        else if (m.op === "bundled") {
          end();
          done(new File([file.slice(0, m.keep), m.tail], file.name));
        } else if (m.op === "failed") {
          end();
          say(tr("{file} couldn't be saved with what's on it: {why}", { file: file.name, why: m.message }));
          done(null);
        }
      }),
    );
  }

  /** Saves `file`, the recording on the stage, with its sidecar as it stands in it, to open as the
   * view stands. The file saved and the hand-written file's text in it, or null where it couldn't
   * be. */
  async function saveWithSidecar(file: File): Promise<{ whole: File; hand: string } | null> {
    const [at, otherwise] = [editor, opens()];
    const files = await sidecarFiles();
    const hand = files && Object.keys(files).find((name) => /\.toml$/i.test(name));
    if (!files || !hand) {
      say(tr("There's no sidecar to save with the recording."));
      return null;
    }
    const from = files[hand];
    try {
      if (otherwise) files[hand] = await edited(from, { op: "view", ...otherwise.view });
    } catch (e) {
      say(tr("{file} couldn't be saved to open as it stands: {why}", { file: file.name, why: e instanceof Error ? e.message : String(e) }));
      return null;
    }
    // The page couldn't read which notes are agents', and has said why.
    if (!corner.agentsToo && at?.text == null) return null;
    await corner.decoded.settled();
    if (at !== editor) return null;
    const whole = await bundled(file, files, without(at));
    if (!whole) return null;
    download(whole.name, whole);
    // `tickwave open` keeps it beside the recording it serves, which a copy elsewhere doesn't change.
    if (at?.name === hand && !(linked && saveTo)) at.bundled(from, files[hand], whole.name, otherwise);
    // What joins another recording, or comes back, is as saved. One without the agents' notes is a copy.
    if (onStage && !onStage.from && !linked && corner.agentsToo) {
      onStage = { ...onStage, file: whole, sidecar: [] };
      corner.decoded.saved();
    }
    return { whole, hand: files[hand] };
  }

  /** Save: the recording saved before, with what has changed on it since, else a conversion or a
   * merge with the table's settings first, with the notes and decoders on the capture in it. Either
   * opens as the view stands. */
  async function saveRecording(): Promise<void> {
    const token = opened;
    const now = result ? null : await stands();
    await editor?.settled();
    if (token !== opened || replacing) return;
    if (result) {
      const shown = result;
      const hand = editor?.text ?? null;
      const holds = resultHand !== null || editor?.holds === true;
      const less = !corner.agentsToo || (editor?.agents.gone.length ?? 0) > 0 || corner.decoded.differs;
      if (!opens() && !less && (hand === null || hand === resultHand || !holds)) {
        download(shown.name, shown);
        corner.state(tr("Saved"), tr("Downloaded {file}", { file: shown.name }));
        return;
      }
      const saved = await saveWithSidecar(shown);
      // One without the agents' notes is a copy: they are still on the page.
      if (saved && result === shown && corner.agentsToo) {
        [result, resultHand] = [saved.whole, saved.hand];
        corner.decoded.saved();
      }
      return;
    }
    [standing, hiding] = [now, []];
    if (inputs.length >= 2) {
      const chosen = mergeSettings();
      if (typeof chosen === "string") refuse(chosen);
      else runMerge(chosen);
      return;
    }
    const c = capture;
    if (!c) return;
    const chosen = shapedSettings();
    if (typeof chosen === "string") {
      refuse(chosen);
      return;
    }
    carrying = carryingAt(chosen);
    hiding = chosen.channels.filter(([source]) => setupHides.has(source)).map(([, name]) => name);
    if (JSON.stringify(chosen) === JSON.stringify({ ...c.settings, offsets: [], keeps: [] })) {
      await showSaved(c.file, c.codes, c.seconds, null, carrying);
    } else run(chosen);
  }

  /** The recording's file as Send names it. */
  const sentName = () => result?.name ?? onStage?.name ?? (fileNameOf(new URL(linked?.src ?? "", location.href)) || "recording.tickwave");

  /** Send's file: the recording as it came where nothing of a sidecar is beside it or changed, else
   * with its sidecar in it. */
  async function send(): Promise<void> {
    if (result) return saveRecording();
    await editor?.settled();
    const file = linked ? await fetched(linked.src, sentName()) : onStage?.file;
    if (!file) return;
    const beside = linked ? linked.annotations != null : onStage!.sidecar.length > 0;
    if ((beside || editor?.altered || !corner.agentsToo || corner.decoded.differs) && (await editor?.read()) != null) await saveWithSidecar(file);
    // Where the notes couldn't be read, the page has said why, and the agents' can't be left out.
    else if (corner.agentsToo) download(file.name, file);
  }

  /** The recording at `src` whole; null where it doesn't arrive, which the page says, or at Cancel. */
  async function fetched(src: string, name: string): Promise<File | null> {
    const stop = new AbortController();
    end();
    undo = () => stop.abort();
    const slow = setTimeout(sayReading, SLOW_MS, name);
    try {
      const r = await fetch(src, { signal: stop.signal });
      if (!r.ok) throw Object.assign(new Error(`HTTP ${r.status}`), { name: "TickwaveHttpError" });
      return new File([await r.blob()], name);
    } catch (e) {
      if (!stop.signal.aborted) amiss({ of: name, say: explain(e instanceof TypeError ? Object.assign(new Error(), { name: "TickwaveNetworkError" }) : e, src, name) });
      return null;
    } finally {
      clearTimeout(slow);
      undo = null;
      idle();
    }
  }

  /** Saves the recording on the stage: with its sidecar as it stands in it, or as it is where that is
   * nothing new. */
  async function saveOnStage(file: File): Promise<void> {
    const token = opened;
    await editor?.settled();
    const asIs = reworked !== null && !editor?.altered && opens() === null && without().length === 0 && !corner.decoded.differs;
    if (asIs) {
      download(file.name, file);
      corner.state(tr("Saved"), tr("Downloaded {file}", { file: file.name }));
    } else if (!(await saveWithSidecar(file))) return;
    if (token !== opened || !reworked) return;
    reworked = null;
    showUnsaved();
  }

  /** Save, wherever what there is to save goes. */
  function keep(): void {
    // What it said before, of an earlier Save too, is no more so.
    clear();
    if (making() && editor?.writing) say(WRITING);
    else if (making()) void still(saveRecording());
    else if (result) void saveRecording();
    else if (linked) void editor?.save(opens());
    else if (onStage) void saveOnStage(onStage.file);
  }
  save.addEventListener("click", keep);

  for (const el of [storing, saveAs]) el.addEventListener("change", () => steps.changed("setup"));
  storing.addEventListener("submit", (e) => {
    e.preventDefault();
    save.click();
  });
  byId("cancel").addEventListener("click", () => {
    letGo();
    end();
    idle();
    if (start.shown) byId("start").focus();
  });
  chosen(addFiles, (files) => void add(files, null));
  chosen(addFolder, (files) => void add(...inFolder(files)));
  // What is dropped on the stage joins what it shows, or opens in place of a recording by its address.
  stage.addEventListener("dragover", (e) => {
    if (local && !joins) return;
    e.preventDefault();
    stage.classList.add("over");
  });
  stage.addEventListener("dragleave", () => stage.classList.remove("over"));
  stage.addEventListener("drop", (e) => {
    stage.classList.remove("over");
    if (local && !joins) return;
    e.preventDefault();
    if (e.dataTransfer) void dropped(e.dataTransfer).then(({ files, folder }) => (joins ? add : take)(files, folder));
  });

  const q = new URLSearchParams(location.search);
  const src = q.get("src");
  if (src) {
    start.address(src, q.get("annotations") ?? "");
    // A local recording goes by its file's name, not by the address it is served at.
    const name = local ? fileNameOf(new URL(src, location.href)) : src;
    const attachment = githubAttachment(src);
    if (attachment !== null) start.attached(src, attachment);
    else void open(src, q.get("annotations"), name, true, undefined, q.get("annotation"), q.get("window"), null, {}, q.get("persistence"), q.get("cursors"));
    if (local) {
      // Beside the recording, under the address only this run's page has.
      const at = new URL(".", new URL(src, location.href));
      at.protocol = "ws:";
      answerAt(at, (used) => told(here.querySelector("tickwave-view"), editor, used), () => corner.read());
    }
  }
}

/** Loads the decoders of the modules at `addresses`: why, for each that gives none. A link from another
 * site can name any address here, so only this page's own server is asked, and not where it leads. */
async function loadModules(addresses: readonly string[]): Promise<string[]> {
  const why: string[] = [];
  for (const address of addresses) {
    let name = tr("a decoder module");
    try {
      const url = new URL(address, location.href);
      // A `data:` address is no other origin's to a fetch.
      if (url.origin !== location.origin) throw new Error(tr("it isn't on this page's server"));
      name = fileNameOf(url);
      const r = await fetch(url, { mode: "same-origin" });
      if (!r.ok) throw new Error(`HTTP ${r.status}`);
      await loadDecoders(new File([await r.blob()], name));
    } catch (e) {
      why.push(tr("Couldn't load {file}: {why}", { file: name, why: e instanceof Error ? e.message : String(e) }));
    }
  }
  return why;
}

/** A failure, in plain words. */
const explain = (e: unknown, src: string, name: string) => explanation(failureOf(e, src, name));

/** A view on this site opens in the site's own Open page. */
function openHere(): void {
  for (const view of document.querySelectorAll<TickwaveView>("tickwave-view")) view.openPage = "open.html";
}

/** Lets each view whose room site.css holds take its own height once it has first drawn. */
function releaseHeld(): void {
  for (const view of document.querySelectorAll("tickwave-view.held")) {
    view.addEventListener("tickwave-ready", () => view.classList.add("laid"), { once: true });
  }
}

// Last, once every binding above has its value.
if (document.body.classList.contains("viewer")) openPage();
openHere();
releaseHeld();
