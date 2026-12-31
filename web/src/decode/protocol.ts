// The messages between the page and the decode worker (tickwave-decode-worker.js). Each answer is
// what crates/decode-wasm's `Session` writes, as data the page draws as it is: the page fits text
// to its widths and paints, and decodes nothing itself.

import type { Analysis, CoreAnnotation, DeclaredPersistence, Waiting } from "../annotations.ts";
import type { FileTail } from "../wasm/client.ts";

/** Columns over a window, in axis ticks: `count` of them, `per` wide, from `x0`. */
export interface Columns {
  readonly x0: number;
  readonly per: number;
  readonly count: number;
}

/** A window a view shows: axis ticks [start, end) over a plot `width` points wide, counted in
 * `columns` where it draws density (a point each from `start` where none are given). `bit` is the
 * least width, CSS px, a sequence's cell takes for its value to show (`Plot.bitPx`); 9 where it
 * gives none. */
export interface DecodeWindow {
  readonly start: number;
  readonly end: number;
  readonly width: number;
  readonly columns?: Columns | null;
  readonly bit?: number;
  /** Whether the page draws the answer, true where not given. One it won't, asked only to find
   * an item, is laid without the lanes the last drawn answer took, and leaves them as they were. */
  readonly drawn?: boolean;
  /** More to decode with it, where that is no more than a window may hold: what lies around an item
   * that a card shows (`MomentAnswer.lacks`). */
  readonly around?: readonly [number, number] | null;
}

/** An item, by its id. */
export interface ItemKey {
  readonly anchor: number;
  readonly kind: number;
  readonly disc: number;
}

/** The order an answer's items come in: under 0 where `a` comes before `b`, 0 where they name the
 * same item. */
export const byKey = (a: ItemKey, b: ItemKey): number => a.anchor - b.anchor || a.kind - b.kind || a.disc - b.disc;

/** A persistence view's grid as the page lays it out: the window in ticks from the occurrence, its
 * columns, and each row's top and height in device px with each trace's value range, the rows in
 * the order a view lays the table's out (a digital trace's own, then one of the rest). */
export interface PersistGrid {
  readonly window: readonly [number, number];
  readonly columns: number;
  readonly rows: readonly { readonly top: number; readonly height: number; readonly values?: readonly (readonly [number, number] | null)[] }[];
}

/** A trace's look on the page's face, by its place in the table: its colour, and its dash in
 * device px, dash and gap lengths, where it has one. */
export interface PersistLook {
  readonly rgb: readonly [number, number, number];
  readonly dash: readonly number[] | null;
}

/** What the page resolved for a fold: the span `@<id>` names where it is one of the page's
 * annotations, each `#<kind>` anchor's starts by its place among the table's anchors, the
 * annotation paint on the paint filter's channel with each annotation's place in sidecar order,
 * the roles the sidecar declares, and whether the view's decode session feeds the fold. */
export interface PersistGiven {
  readonly span?: readonly [number, number] | null;
  readonly occurrences?: readonly (readonly [number, readonly number[]])[];
  readonly paint?: readonly { readonly span: readonly [number, number]; readonly role: string; readonly arrival: number }[];
  readonly roles?: readonly string[];
  readonly decode?: boolean;
  /** The view shows a channel moved or trimmed: the fold, which reads the recording as converted,
   * refuses. */
  readonly shaped?: boolean;
}

/** Where a fold stands, its counts by its table's anchors: the occurrences folded, their totals
 * where known, the key's words while it waits, why its walk of the decode failed, and why it
 * can't fold, in the words a check gives; and by trace, each analog trace's least and greatest
 * value over the window so far, [low, high], in its row's range or not, null for a digital one or
 * one with none yet. */
export interface PersistState {
  /** Of the table's own anchor where that is a decoded kind: what is usual of it, null until that is
   * known, and where along the recording it was found so far. */
  readonly usual: Usual | null;
  readonly starts: readonly number[];
  readonly folded: readonly number[];
  readonly total: readonly (number | null)[];
  readonly complete: boolean;
  readonly waiting: string | null;
  readonly failed: string | null;
  readonly refused: string | null;
  readonly shown: readonly (readonly [number, number] | null)[];
}

/** The usual time between two of what a persistence view is taken at, or how long one usually lasts. */
export type Usual = { readonly between: number } | { readonly lasts: number };

/** A decoder as a persistence view may be taken at what it decodes: what it reads, as ports and
 * channels, and how many it has found so far of each kind. */
export interface LaidDecoder {
  readonly id: string;
  readonly shown: string;
  readonly on: readonly (readonly [string, string])[];
  readonly kinds: readonly (readonly [string, number])[];
}

/** A trace's count at a pixel, and the occurrences its anchor has folded. */
export interface CountAt {
  readonly trace: number;
  readonly count: number;
  readonly folded: number;
}

/** What a reader changes: an analysis's settings, analyses added as `[[decode]]` tables or as a
 * preset's stack on the recording's channels, an analysis removed with whatever reads it, an
 * analysis's wire port put on another channel, or on none, an analysis moved among its
 * siblings, or one named. Each names its analysis by its id: a change sent before the page has heard of another
 * would find another analysis at its place. */
export type Change =
  | { readonly settings: { readonly analysis: string; readonly values: Readonly<Record<string, unknown>> } }
  | { readonly add: readonly Analysis[] }
  | { readonly preset: string }
  | { readonly remove: string }
  | { readonly input: { readonly analysis: string; readonly port: string; readonly channel: string | null } }
  /** The analysis's ports and settings as its form gives them, made at once: a port by name on a
   * channel, or on none where null; a setting by name, typed or not, as `settings` takes it. */
  | {
      readonly edit: {
        readonly analysis: string;
        readonly inputs: Readonly<Record<string, string | null>>;
        readonly values: Readonly<Record<string, unknown>>;
      };
    }
  /** The analysis moved to place `to` among its siblings, with everything stacked on it: nothing
   * decodes again. */
  | { readonly move: { readonly analysis: string; readonly to: number } }
  /** The analysis called `to`, as typed: by its decoder's own name where that says none. Nothing
   * decodes again. */
  | { readonly name: { readonly analysis: string; readonly to: string } };

/** What a view shaping a capture does to one channel, by its name in the recording: its move in
 * whole axis ticks, and the span of its own data it keeps, from and to in whole axis ticks before
 * the move, or null for all of it. */
export interface ShapedChannel {
  readonly channel: string;
  readonly by: number;
  readonly keep: readonly [number, number] | null;
}

/** Each channel moved or trimmed. */
export type Shape = readonly ShapedChannel[];

/** How values are written that a decoder says no notation of. */
export type Values = "hex" | "decimal" | "binary";

export type DecodeRequest =
  /** Binds a sidecar's `[[decode]]` tables and its aliases of decoded items, as the viewer's
   * sidecar read gives them, over the recording at `url` or in `file`, replacing what `key` had
   * bound. `tail`, the viewer's copy of a URL's end, stands in for the worker's own first read.
   * Each read gives up after `timeout` ms; the worker keeps at most `keepBytes` of the file
   * besides its decode record, 1 MiB at least. The sessions of one URL or one `File` share the
   * bytes read and the blocks decoded from them, with the first one's `timeout` and `keepBytes`.
   * With `ladders` false, the session builds each of the decode record's density overviews as
   * its finest level alone, without the ladder of coarser levels: for a view that shows a few
   * items, as an inset does. `generators`, the sidecar's generators' names, are names an analysis
   * a reader adds doesn't take. `shape` reads the recording with channels moved and trimmed, as
   * the `shape` request sets them. `expected` are the errors a reader expects, as an `expect`
   * answered them. `values` and `listAtMost` are as their own requests set them. Answers `Bound`. */
  | {
      id: number;
      op: "bind";
      key: string;
      url?: string;
      tail?: FileTail;
      file?: File;
      tables: readonly Analysis[];
      aliases: readonly Waiting[];
      timeout?: number;
      keepBytes?: number;
      ladders?: boolean;
      generators?: readonly string[];
      shape?: Shape;
      errors?: boolean;
      expected?: Expected;
      values?: Values;
      listAtMost?: number;
    }
  /** The window a view shows, numbered `gen`: a higher one replaces it. Answers `LaneAnswer[]`
   * once its chains have derived it, or an AbortError where a higher one came first. */
  | { id: number; op: "window"; key: string; gen: number; window: DecodeWindow }
  /** Item `item` of analysis `analysis`, as the Selected tab shows it: `Selected`, or null where
   * the window last asked for holds no such item. */
  | { id: number; op: "select"; key: string; analysis: number; item: ItemKey }
  /** What happened over a note's ticks [`start`, `end`), on the `channels` it names, once the bytes
   * that say it have come: `MomentAnswer`, or null where that is too long to say it of. */
  | { id: number; op: "noteMoment"; key: string; start: number; end: number; channels: readonly string[] }
  /** The item a citation names, and the item in full where the window last asked for holds it:
   * `Cited`, its window narrowed from `window`, the one the view shows, where given. */
  | { id: number; op: "cite"; key: string; citation: string; window?: DecodeWindow }
  /** The window in which analysis `analysis` draws its items about tick `at` apart, as boxes, for
   * a click on a column its track counts, narrowed from `window`, the one the view shows:
   * `[start, end]`, or null where it has no such analysis. */
  | { id: number; op: "apart"; key: string; analysis: number; at: number; window: DecodeWindow }
  /** The nearest stretch of ticks past `at`, or before it where not `next`, where an analysis's
   * row of kind `kind` counts items, by its record's overview or its pass's tally: `Stretch`. */
  | { id: number; op: "stretch"; key: string; analysis: number; kind: number; at: number; next: boolean }
  /** The items of an analysis that meet the window, its kinds `hidden` left out: `ItemAt[]`, in the
   * order they start. */
  | { id: number; op: "items"; key: string; analysis: number; hidden: readonly number[] }
  /** Has a list as `ask` says, in place of the one before, or with null lets that go. Answers
   * `Listed` once its rows are there, or null where it was let go or another was asked for since;
   * the progress pushes say how far it is meanwhile. */
  | { id: number; op: "listOn"; key: string; ask: ListAsk | null }
  /** Rows [a, b) of part `n` of the list, and the row of `item` where it has one: `ListPage`, or null
   * where the list has no such part, or no more. */
  | { id: number; op: "list"; key: string; n: number; rows: readonly [number, number]; item: ItemKey | null }
  /** By the counts, how many rows of the list come before each edge of `columns` equal spans of the
   * recording: a `Float64Array` of one more, the last all of them. Empty where there is no list. */
  | { id: number; op: "listCounts"; key: string; columns: number }
  /** All rows of the list for a file, whatever part it has: "begin" reads from its first row on, "on"
   * goes on, and "stop" lets go. Answers the next of them, `RowsRead`, or null where none are being
   * read, as once a change of the decode let them go. */
  | { id: number; op: "listAll"; key: string; go: "begin" | "on" | "stop" }
  /** Finds what `typed` spells among the items of every analysis, in place of what the session
   * looked for before, its rows holding the notes that match too, where each starts and ends: whether
   * it looks for anything, as it doesn't for text of no word. The progress pushes say how it goes
   * on (`Finding`), with any change of the decode too, which has it start over. */
  | { id: number; op: "find"; key: string; typed: string; notes: readonly number[] }
  /** Rows [a, b) of what the find has found so far, or of the errors, as `narrowed` leaves them, and
   * the row of `item` where it is one: `FoundPage`, or null where there is no such search. */
  | { id: number; op: "found"; key: string; errors: boolean; narrowed: Narrowed; rows: readonly [number, number]; item: PlacedKey | null }
  /** A reader `expects` the errors of group `of`, or does no longer: they are among the errors no
   * more, and nothing marks them. Answers `Expected`, all a reader expects now. */
  | { id: number; op: "expect"; key: string; of: GroupKey; expects: boolean }
  /** A reader expects the errors `all` and no others. Answers `all`. */
  | { id: number; op: "expectOnly"; key: string; all: Expected }
  /** Values are written as `values` has it where their decoder says nothing of how: hex until told. The
   * window comes again in those words, before the answer where one was answered. Answers null. */
  | { id: number; op: "values"; key: string; values: Values }
  /** A list holds `items` at most from now on. Answers null, and the page asks for its list again. */
  | { id: number; op: "listAtMost"; key: string; items: number }
  /** What stays decoded of the list of `analysis`, by its id, or of the longest, while `window` is in
   * sight: `Keeps`, or null where nothing is decoded. */
  | { id: number; op: "keeps"; key: string; analysis: string | null; window: readonly [number, number]; columns: number }
  /** Where each row of the list `of` starts, in their order, and then where each ends, or starts where
   * its end isn't known: a `Float64Array`. */
  | { id: number; op: "spans"; key: string; of: RowsOf }
  /** What stands at the view's foot beside `notes` notes, which a reader may add to where they
   * `mayWrite`: `FootEntry[]`. The progress pushes bring it again as it changes. */
  | { id: number; op: "foot"; key: string; notes: number; mayWrite: boolean }
  /** Which of `texts` match `typed` as a find's notes do, and the time it writes, where it writes
   * one of a recording `length` ticks of `timebase` long: `TypedOf`. */
  | { id: number; op: "typed"; typed: string; texts: readonly string[]; timebase: { readonly num: number; readonly den: number }; length: number }
  /** `choices` ranked against `typed` as a fuzzy filter does, best first, those it doesn't match
   * left out: `Ranked`. Every choice in order where `typed` is empty. */
  | { id: number; op: "rank"; typed: string; choices: readonly string[] }
  /** Rows [a, b) of the lines of text of part `n` of the list, `columns` characters at most to each, or
   * 0 for a row a line: `TextPage`, or null as for "list". */
  | { id: number; op: "text"; key: string; n: number; rows: readonly [number, number]; columns: number }
  /** Where alias `alias` stands in this decode, and whether its chain's settings differ from the
   * recording's: `AliasState`, or null for no alias of that id. */
  | { id: number; op: "aliasState"; key: string; alias: string }
  /** Resolves the item a citation names as an alias with no fields of its own, drawn nowhere, for
   * a page that cites it directly: `aliasState` and `useRecording` then take the citation. */
  | { id: number; op: "watch"; key: string; citation: string }
  /** Takes the settings `text`'s `[[decode]]` tables give: `Analyses`, or an error saying why not,
   * the analyses left as they were. */
  | { id: number; op: "setRecipe"; key: string; text: string }
  /** With `on`, alias `alias`'s chain takes the recording's settings again, the reader's kept;
   * without, the reader's back: `Analyses`. */
  | { id: number; op: "useRecording"; key: string; alias: string; on: boolean }
  /** With `on`, every analysis takes the recording's settings again, as the tables bound it, the
   * reader's kept; without, the reader's back: `Analyses`. */
  | { id: number; op: "useRecordingAll"; key: string; on: boolean }
  /** Answers `Analyses`, the analyses as bound again; a change refused says why in `refused`. Null,
   * and nothing changed, where the decode no longer holds the analysis the change is of. */
  | { id: number; op: "change"; key: string; change: Change }
  /** Reads the recording with each channel named moved and trimmed, in place of the shape it had,
   * and binds the analyses as the reader has them afresh over it: `Analyses`, or an error saying why
   * not, such as a name the recording hasn't, the decode left as it was. */
  | { id: number; op: "shape"; key: string; shape: Shape }
  /** Loads the decoders of the WASM module `bytes`, each in place of one of its name from a module
   * before, for every recording bound from then on, and for one bound already once it takes them:
   * their names, or an error saying why it has none. */
  | { id: number; op: "module"; bytes: Uint8Array }
  /** Has the tables name the decoders loaded so far, and binds the analyses as the reader has them
   * afresh where that changes what they bind, such as one left out for want of its decoder:
   * `Analyses`. */
  | { id: number; op: "takeDecoders"; key: string }
  /** The name the page shows each channel under, by its recorded name: `Analyses`, whose `add` starts
   * each port on the channel shown under its name. */
  | { id: number; op: "names"; key: string; names: Readonly<Record<string, string>> }
  /** What a persistence view may be taken at of what is decoded so far: `LaidDecoder[]`. */
  | { id: number; op: "laid"; key: string }
  /** The reads the worker has made for the recording: `Fetched`. */
  | { id: number; op: "fetched"; key: string }
  /** Lets the recording go. */
  | { id: number; op: "close"; key: string }
  /** Starts a persistence view's fold of `table` over the recording at `url` or in `file`, as
   * `bind` reads it and sharing its bytes, replacing the fold `key` had. `decode`, the key of the
   * view's decode session, feeds it where the table needs decoded items. Answers null once it
   * starts; `persisted` pushes say how it grows. */
  | {
      id: number;
      op: "persist";
      key: string;
      url?: string;
      tail?: FileTail;
      file?: File;
      timeout?: number;
      keepBytes?: number;
      decode?: string;
      table: DeclaredPersistence;
      grid: PersistGrid;
      colours: readonly PersistLook[];
      given: PersistGiven;
    }
  /** More of what the page resolved for fold `key`. */
  | { id: number; op: "persistGiven"; key: string; given: PersistGiven }
  /** The traces' looks on another face: the fold's image shaded again, with no refold. */
  | { id: number; op: "persistColours"; key: string; colours: readonly PersistLook[] }
  /** Each trace's count at device pixel (x, y) of fold `key`'s grid: `CountAt[]`. */
  | { id: number; op: "persistAt"; key: string; x: number; y: number }
  /** Stops fold `key` and lets it go. */
  | { id: number; op: "persistStop"; key: string };

export type ToDecodeWorker = DecodeRequest | { op: "abort"; id: number };

export type DecodeReply =
  | { id: number; ok: true; value: unknown }
  /** A window's answer. */
  | { id: number; ok: true; key: string; lanes: PostedLane[] }
  | { id: number; ok: false; name: string; message: string };

/** What the worker sends unasked, as a bound recording's passes run. */
export type DecodePush =
  /** How far each analysis's pass has gone, the view's line on the decode record, where the
   * List's span, the find and the errors stand, and the foot where it was asked for, at most every
   * 100 ms while one runs. */
  | {
      push: "progress";
      key: string;
      progress: Progress[];
      line: RecordLine | null;
      listing: Listed | null;
      finding: Finding | null;
      errors: Errors | null;
      foot: readonly FootEntry[] | null;
    }
  /** The aliases that changed, each in place in the arrays of the bind's `aliases` (`withChanged`). */
  | { push: "aliases"; key: string; changed: readonly AliasChange[] }
  /** The analyses, when what they take from the record changes. */
  | { push: "decoders"; key: string; analyses: Analyses }
  /** Window `gen` again, when what it draws changed after its answer. */
  | { push: "window"; key: string; gen: number; lanes: LaneAnswer[] }
  /** The decode, a bind still out among them, or a fold, under its own key, can't go on. `again`: a
   * read failed, and is made again until it lands (`recovered`), a request that waits for it
   * meanwhile unanswered. Otherwise nothing steps the decode until the next request, and the fold
   * folds no more. */
  | { push: "failed"; key: string; name: string; message: string; again: boolean }
  /** Every read `failed` told of with `again` has landed since, or is wanted no more. */
  | { push: "recovered"; key: string }
  /** Fold `key`'s image as it grows, at most every 100 ms and once when it can go no further: each
   * trace's pixels of the grid shaded, one trace under the other in the table's order, transferred,
   * null for a grid of none; and where it stands. */
  | ({ push: "persisted"; key: string; bitmap: ImageBitmap | null } & PersistState);

/** An analysis's answer as the worker posts it: an item that was in the answer posted before it is
 * its place there (`posted.ts`). */
export type PostedLane = Omit<LaneAnswer, "items"> & { readonly items?: readonly (ItemAnswer | number)[] };

/** An analysis's answer as the session writes it, its paint a `[role, start, end]` a span. */
export type SessionLane = Omit<LaneAnswer, "paint"> & { readonly paint?: readonly (readonly [number, number, number])[] };

export type FromDecodeWorker = DecodeReply | Exclude<DecodePush, { push: "window" }> | { push: "window"; key: string; gen: number; lanes: PostedLane[] };

/** The default for each read's timeout, ms: a read blocks the worker until it ends. */
export const READ_TIMEOUT = 20_000;

/** A setting a decoder takes, its type's bounds, and the value bound. */
export interface SettingInfo {
  readonly name: string;
  /** What a form calls it, where its decoder gives words for it; `name` is its key. */
  readonly label: string | null;
  readonly about: string | null;
  readonly notation: string | null;
  readonly entries: string | null;
  readonly value: unknown;
  /** The value as the tab shows it: a whole number in its notation, a list's rows so, a time as
   * it reads, a flag or a name as it is. */
  readonly text: unknown;
  /** The value the recording's tables set, in words ("off", "20 ms", "1, 2"), where this differs
   * from it; null where it doesn't, or the recording's tables hold no analysis of its id. */
  readonly recorded: string | null;
  /** Where the recording's tables hold no analysis of its id, its decoder's default in words, where
   * this differs from it; null otherwise. */
  readonly byDefault: string | null;
  /** What it takes, as a sentence, as a refused value is told. */
  readonly takes: string;
  readonly type: "flag" | "int" | "choice" | "list" | "time" | "decimal" | "other";
  readonly default?: unknown;
  /** The default as `text` gives a value: in its notation, a list's rows so, a time as it reads. */
  readonly defaultText?: unknown;
  readonly min?: number;
  readonly max?: number;
  readonly names?: readonly string[];
  readonly atMost?: number;
  /** A decimal's places: it holds no more. */
  readonly places?: number;
  /** A whole number's least and greatest, or a list row's, in its notation, or a decimal's: what
   * its value is set as wide as. */
  readonly bounds?: readonly [string, string];
}

/** Where a row's counts say its nearest items lie: `[start, end]` in ticks, or null for none;
 * `whole` where those counts reach the recording's end that way, rather than as far as the pass
 * has come. */
export interface Stretch {
  readonly stretch: readonly [number, number] | null;
  readonly whole: boolean;
}

/** An analysis as bound. */
export interface AnalysisInfo {
  readonly id: string;
  readonly label: string;
  readonly decoder: string;
  readonly version: number;
  /** The analysis it reads, by its place; null for one that reads the wire. */
  readonly reads: number | null;
  /** The lanes its track lays its items on. */
  readonly lanes: number;
  /** Its rows as a view lists them, in their order: each one's first lane, its lanes, its name where
   * it has one, and the row of `bits` that draws its items' parts, null for none. */
  readonly listed: readonly (readonly [lane: number, lanes: number, name: string | null, bits: number | null])[];
  /** The one of them that stands for it. */
  readonly lead: number;
  /** The rows under them that draw its items' parts and bits, on the wire: each one's name, and the
   * rows whose items' it draws, by their first lanes. None for one that reads another analysis. */
  readonly bits: readonly (readonly [string, readonly number[]])[];
  readonly kinds: readonly string[];
  /** The first lane of the row each kind draws in. */
  readonly kindLanes: readonly number[];
  readonly roles: readonly string[];
  /** Its kinds that read as text, by their place in `kinds`, and what the Text tab calls each. */
  readonly texts: readonly (readonly [number, string])[];
  readonly inputs: readonly (readonly [string, string | { readonly analysis: string }])[];
  /** The one of them that it reads its clock on, by its port. */
  readonly clock: string | null;
  readonly settings: readonly SettingInfo[];
  /** Its line about the decode record, in the worker's words and in plain ones. */
  readonly record: string;
  readonly recordSaid: string;
  /** Whether the record gives its chain whole. */
  readonly held: boolean;
  /** Where its result comes from: the record, which gives its chain whole, or the pass, with why
   * not the record. */
  readonly from: "record" | "pass" | "window";
  readonly why: string | null;
}

/** A decoder or a preset that can be added: what it's called, what stands beside that, and its
 * tables as its form starts them, each with its settings at their defaults. */
export interface Offer {
  readonly says: string;
  readonly hint: string | null;
  readonly tables: readonly Analysis[];
  readonly settings: readonly (readonly SettingInfo[])[];
}

export interface DecoderInfo {
  readonly name: string;
  readonly version: number;
  readonly label: string;
  readonly wire: boolean;
  /** Each wire port. `called` is what a form calls it, both its names where it has two. */
  readonly ports: readonly { readonly name: string; readonly called: string; readonly optional: boolean; readonly about: string | null }[];
  /** Its runs of ports of which a binding gives the first few. */
  readonly lines: readonly LinesInfo[];
}

/** A run of a decoder's ports, such as the data lines of a bus that comes in several widths: how many
 * it takes, the fewest first, and the place of its first among the decoder's. */
export interface LinesInfo {
  readonly name: string;
  readonly counts: readonly number[];
  readonly first: number;
}

/** What a list is of, and where in it the reader is (`Session::list_on`). */
export interface ListAsk {
  readonly analysis: number;
  /** The items of every kind `but` these, or the lines of this kind's `text`. */
  readonly shows: { readonly but: readonly number[] } | { readonly text: number };
  /** All that it is kept to, axis ticks [a, b). */
  readonly of: readonly [number, number];
  /** What is the first in sight: the row with so many before it, by the counts, or the first from a
   * tick on; and how many rows are, or of text how many bytes. */
  readonly near: ListNear;
  readonly seen: number;
}
export type ListNear = { readonly row: number } | { readonly time: number };

/** Where a list stands: which part of it there is, or is being decoded, by its number `n`, and by the
 * counts how many rows it has in all, how many of them before that part and before its end. A list is
 * `whole` where the part is all of it. */
export interface Listed {
  readonly n: number;
  readonly state: "waiting" | "decoding" | "listed" | "too many";
  /** The share decoded, while it is. */
  readonly done: number | null;
  readonly whole: boolean;
  /** Asked for again as it is, it would have more rows around those in sight. */
  readonly more: boolean;
  /** The part has the rows that start in this stretch, axis ticks [a, b). */
  readonly at: readonly [number, number];
  readonly total: number;
  readonly first: number;
  readonly end: number;
  /** Whether those are so to the row. */
  readonly exact: boolean;
  /** Whether it is its rows that are counted, not other kinds' beside them, nor its text's bytes. */
  readonly apart: boolean;
}

/** What stays decoded of the list of `analysis`, by its place, `all` rows long by the counts: about so
 * many `rows` of it, those that start in the stretch `at`. `columns` has how many rows start in each of
 * so many equal spans of the recording. */
export interface Keeps {
  readonly analysis: number;
  readonly all: number;
  readonly rows: number;
  readonly at: readonly [number, number];
  readonly columns: readonly number[];
}

/** More of a list's rows as a file has them, a line each, and the share of them all that is read: 1
 * with the last. */
export interface RowsRead {
  readonly text: string;
  readonly rows: number;
  /** Where each starts and ends, of items; none of text. */
  readonly spans: ArrayLike<number>;
  readonly share: number;
}

/** Where a find stands (`find`). */
export interface Finding {
  /** Tells one find from the next, and from itself started over. */
  readonly n: number;
  /** How many matches it has found, whatever their kinds. */
  readonly found: number;
  /** How far on the axis it has looked. */
  readonly at: number;
  readonly over: boolean;
}

/** Where the search of the whole capture for its errors stands (`bind`'s `errors`). */
export interface Errors {
  /** Changes where some of it starts over. */
  readonly n: number;
  readonly found: number;
  /** How many more came by that a reader expects. */
  readonly expected: number;
  /** It holds as many as it takes, and looks for no more. */
  readonly full: boolean;
  /** How far on the axis every one is found. */
  readonly at: number;
  readonly over: boolean;
  /** Why some may be missing, once it is over. */
  readonly says: string | null;
  /** Where each analysis's start, in order of time, by its place. */
  readonly ticks: readonly Float64Array[];
}

/** Choices ranked against what was typed: their places, best first, and the characters of each
 * that matched, by their places in it. */
export interface Ranked {
  readonly order: readonly number[];
  readonly matched: readonly (readonly number[])[];
}

export interface Analyses {
  readonly analyses: readonly AnalysisInfo[];
  /** The channels the decode paints by who drives them, each with the analysis, by its place,
   * whose items paint it, in the analyses' order. */
  readonly painted: readonly (readonly [string, number])[];
  /** The decode record: read, ignored and why, or none. */
  readonly record: "read" | { readonly ignored: string } | null;
  /** Why each analysis of `tables` that doesn't bind was left out, as `annotations check` names it. */
  readonly leftOut: readonly string[];
  /** The ids of those analyses, in the same order. */
  readonly leftOutIds: readonly string[];
  /** Why the last change was refused. */
  readonly refused: string | null;
  /** Where it refused a value a form gave a setting, which: the table's place among those the
   * change gave (0 for an analysis's own form), and the setting's name. */
  readonly refusedSetting: { readonly table: number; readonly name: string } | null;
  /** Whether the analyses as the reader has them differ from those the tables bound. */
  readonly differs: boolean;
  /** Whether a "use the recording's settings" control holds the reader's, to put back. */
  readonly mine: boolean;
  /** Whether the recording has `[[decode]]` tables, whose settings a reader's can go back to. */
  readonly recordingTables: boolean;
  readonly channels: readonly string[];
  /** Each channel's edges in all, by its place among `channels`; null where they aren't known. */
  readonly edges: readonly (number | null)[];
  readonly decoders: readonly DecoderInfo[];
  readonly presets: readonly string[];
  readonly add: readonly Offer[];
  /** The analyses' places in the order their tracks show: each under the one it reads. */
  readonly order: readonly number[];
  /** The analyses as `[[decode]]` tables, changes and all. */
  readonly tables: readonly Analysis[];
  /** The same as a sidecar's `[[decode]]` tables in TOML: a view's `recipe`. */
  readonly recipe: string;
}

export interface Progress {
  /** Where nothing before it will change, on the axis; null for everywhere. */
  readonly settled: number | null;
  readonly finished: number | null;
  /** Whether it gives nothing more: it has finished, or its decoder broke a rule and was stopped,
   * which never finishes. */
  readonly over: boolean;
  /** The share of the recording its pass has settled, until it's over; null once it is. */
  readonly done: number | null;
  /** The items it counts: those its pass closed that are no part of another, or the record's
   * count of them where it gives the analysis whole. */
  readonly items: number;
  /** The pass as the decoder dialog says it: decoded, or how far, or where its decoder stopped and
   * why, with the items so far. */
  readonly pass: string;
}

export interface Aliases {
  readonly markers: readonly AliasMarker[];
  /** Each alias's citation and its state, as a line. */
  readonly lines: readonly (readonly [string, string])[];
  /** Each alias as an annotation lane draws it, in sidecar order. */
  readonly annotations: readonly AliasAnnotation[];
}

export interface AliasMarker {
  readonly tick: number;
  readonly place: number;
  readonly text: string;
  readonly look: "current" | "pending" | "missing";
  readonly hover: string;
}

/** An alias that changed, at its place `at` in each of the arrays of `Aliases`. */
export interface AliasChange {
  readonly at: number;
  readonly marker: AliasMarker;
  readonly line: readonly [string, string];
  readonly annotation: AliasAnnotation;
}

/** `aliases` with `changed` in place: new arrays, the entries that didn't change shared. */
export function withChanged(aliases: Aliases, changed: readonly AliasChange[]): Aliases {
  const [markers, lines, annotations] = [[...aliases.markers], [...aliases.lines], [...aliases.annotations]];
  for (const c of changed) [markers[c.at], lines[c.at], annotations[c.at]] = [c.marker, c.line, c.annotation];
  return { markers, lines, annotations };
}

/** An alias of a decoded item as an annotation lane draws it: its place among the sidecar's
 * annotations, the place of the analysis it cites among those bound (null where it names none
 * bound), its anchor on the axis, where its lane and label sit in every state, how it looks and
 * where it stands, and the annotation it stands for: resolved while current, else its own fields
 * at its anchor. `deriving` while its item derives from a record's checkpoint. */
export interface AliasAnnotation {
  readonly place: number;
  readonly analysis: number | null;
  readonly anchor: number;
  readonly look: "current" | "pending" | "missing";
  readonly state: string;
  readonly deriving: boolean;
  readonly annotation: CoreAnnotation;
}

/** Where an alias stands in a decode, as a reference's line says it, whether its chain's settings
 * differ from the recording's, and whether the reader's are kept while it takes the recording's. */
export interface AliasState {
  readonly look: "current" | "pending" | "missing";
  readonly line: string;
  /** Its label while current; null otherwise. */
  readonly label: string | null;
  readonly differs: boolean;
  readonly mine: boolean;
}

export interface Bound {
  readonly analyses: Analyses;
  readonly aliases: Aliases;
  readonly progress: readonly Progress[];
  /** The view's line on the decode record, where it doesn't give every analysis whole, with the
   * passes' progress. */
  readonly line: RecordLine | null;
}

/** A line on the decode record in plain words, and in the worker's. */
export interface RecordLine {
  readonly said: string;
  readonly worker: string;
}

/** A spanned field of an item on the wire: what it tries to show, fullest first, the role that
 * drives it by its place among the analysis's, and its sequence's elements once they are wide
 * enough to read. */
export interface PartAnswer {
  readonly start: number;
  readonly end: number;
  readonly role: number | null;
  readonly texts: readonly [string, string, string];
  readonly elements: readonly (readonly [number, number, string])[] | null;
}

export type Cut = "gap" | "recording-end" | "too-dense";

export interface ItemAnswer {
  readonly cut: Cut | null;
  readonly key: ItemKey;
  readonly start: number;
  readonly end: number;
  /** Not closed yet: `end` is where the decode has settled. */
  readonly open: boolean;
  /** Its lane, null where every lane of its row is taken. */
  readonly lane: number | null;
  readonly row: number;
  readonly condition: boolean;
  /** Its labels, fullest first: the page draws the first that fits. */
  readonly labels: readonly string[];
  readonly hover: string;
  readonly parts: readonly PartAnswer[];
  /** Left out where nothing went wrong with it. */
  readonly wrong?: Wrong;
}

/** What went wrong with an item that stands for others: the first error that happened to it. Or that
 * the item is an error itself. */
export interface Wrong {
  /** Its own words and the error's; null of an error, whose labels say it. */
  readonly both: string | null;
  /** The error's labels, fullest first. */
  readonly error: readonly string[];
  /** An error that happened to nothing in the row that stands for its decoder: that row draws it
   * itself. */
  readonly apart: boolean;
}

/** One row's columns where its analysis's items crowd: the lanes it takes, from the first, how many
 * of its items start in each column, parts included, and how many of those are conditions. */
export interface DensityRow {
  readonly lane: number;
  readonly lanes: number;
  readonly counts: readonly number[];
  readonly marked: readonly number[];
}

/** What a row says whose items say their text, as a UART's bytes do: where they are too narrow for
 * their own words, its stretches are drawn in place of theirs. */
export interface SaidRow {
  /** Its first lane. */
  readonly row: number;
  /** How long the longest of those items is, in ticks. */
  readonly widest: number;
  /** In time order: a line of text each, or as much of one as comes before a wide gap. */
  readonly stretches: readonly SaidAnswer[];
}

export interface SaidAnswer {
  /** Its first item and its last. */
  readonly first: ItemKey;
  readonly last: ItemKey;
  readonly text: string;
  /** Where the item each of its characters came from ends. */
  readonly ends: readonly number[];
}

/** What one analysis draws over the window: how many of each row's items start in each column,
 * where they would crowd, a row with none there left out; else its items and who drives the wire. */
export interface LaneAnswer {
  readonly analysis: number;
  readonly settled: number | null;
  readonly lost: readonly (readonly [number, number])[];
  /** Where its decoder broke a rule and was stopped, or one it's stacked on was, and what a tip says
   * of it, a line each. From there on nothing comes, and `settled` is no further. Null of a
   * provisional window, whatever its own decoder did. */
  readonly stopped: { readonly at: number; readonly said: string } | null;
  /** Decoded on the window alone, ahead of the pass. */
  readonly provisional: boolean;
  readonly deriving: boolean;
  /** The window was too far from a checkpoint to derive. */
  readonly skipped: boolean;
  /** Where its pass must settle before the window, skipped ahead of it, is worth asking for again.
   * Null where nothing waits, and of an analysis stacked on another, whose window derives with
   * that one's. */
  readonly waits: number | null;
  readonly density?: { readonly rows: readonly DensityRow[] };
  readonly items?: readonly ItemAnswer[];
  /** The rows of those items that say their text; left out where its schema has none. */
  readonly said?: readonly SaidRow[];
  /** Who drives the wire, flat: a role, where it starts and where it ends, and so on. */
  readonly paint?: Float64Array;
}

/** An item, by its analysis and key, and its span on the axis, where the store holds it. */
export interface ItemAt {
  readonly analysis: number;
  readonly key: ItemKey;
  readonly start: number | null;
  readonly end: number | null;
  readonly frameEnd: number | null;
}

/** A cell of a card: a value the item holds, at the stretch of time it was read from. */
export interface CellAnswer {
  readonly name: string;
  /** Its value, fullest first. */
  readonly texts: readonly string[];
  readonly start: number;
  readonly end: number;
  /** The role that drives the wire there. */
  readonly driver: string | null;
  /** The part it stands for, where it stands for one. */
  readonly part: ItemAt | null;
  /** Which of the card's lines it is on. */
  readonly line: number;
  /** Whether the part is an error that no reader expects. */
  readonly error: boolean;
  /** The sequence its field holds: [name or index, value, offset from the cell's start]. */
  readonly elements: readonly (readonly [string, string, string])[];
  readonly moreElements: number;
}

/** What happened while an item or a note lasted. */
export interface MomentAnswer {
  /** How many points wide it is drawn: what would crowd there comes as counts. */
  readonly wide: number;
  /** The stretch of the axis to draw, and how long that is, in words. */
  readonly stretch: readonly [number, number];
  readonly says: string;
  /** All that it may say something of, where the window's decode doesn't hold the whole of that
   * (`DecodeWindow.around`). */
  readonly lacks: readonly [number, number] | null;
  /** Each wire the item's decoder reads or the note names, one that is painted first: what it did
   * meanwhile, null where the worker doesn't hold the bytes that say it, and where it is painted,
   * who drives it over the stretch: `spans` as `LaneAnswer.paint`, by the roles of analysis `by`. */
  readonly wires: readonly { readonly channel: string; readonly did: string | null; readonly paint: { readonly by: number; readonly spans: readonly number[] } | null }[];
  /** What each other decoder found: its row's items over the stretch, the one it says, null where
   * nothing is near, that one's words, the fullest first, and when that is. */
  readonly beside: readonly { readonly lane: LaneAnswer; readonly analysis: number; readonly at: ItemAt | null; readonly error: boolean; readonly texts: readonly string[]; readonly when: string }[];
}

/** An error by its group, as a reader may expect it, and what that group is called. */
export interface ErrorOf {
  readonly of: GroupKey;
  readonly says: string;
  readonly expected: boolean;
  /** Whether the item is the error itself, not one that it happened to. */
  readonly own: boolean;
}

export interface Selected {
  readonly cut: Cut | null;
  readonly analysis: number;
  readonly key: ItemKey;
  /** Only frameEnd may use the decode's settlement while the item is open. */
  readonly start: number;
  readonly end: number | null;
  readonly frameEnd: number;
  /** Its kind's name, which previous and next step through. */
  readonly kind: string;
  /** Whether its kind is a summary kind, as a session is: what the List can list the span of. */
  readonly summary: boolean;
  readonly heading: string;
  /** When it starts, and how long it lasts where its end is recorded. */
  readonly when: readonly [string, string | null];
  /** Null where it is complete. */
  readonly status: string | null;
  /** Why its track marks it, where it is a condition. */
  readonly marked: string | null;
  readonly citation: string;
  readonly fields: readonly (readonly [string, string])[];
  readonly cells: readonly CellAnswer[];
  /** How many more cells it has than are given, and the first part among them. */
  readonly moreCells: number;
  readonly after: ItemAt | null;
  /** The item it is part of, and that one's heading. */
  readonly parent: { readonly at: ItemAt; readonly says: string } | null;
  /** Which of its row it is, from 1, and how many the row holds so far; null where neither is
   * known. */
  readonly nth: readonly [number, number] | null;
  /** What went wrong with it. */
  readonly error: ErrorOf | null;
  /** Null where it doesn't lie on the axis. */
  readonly moment: MomentAnswer | null;
  readonly unknowns: readonly string[];
  /** Each link: its role, its item's citation and, where the decode holds that item, its name in
   * words, as "the SWD transfer Read AP 0x0C: OK". */
  readonly links: readonly { readonly role: string; readonly citation: string; readonly name: string | null; readonly target: ItemAt | null }[];
  readonly readers: readonly { readonly at: ItemAt; readonly title: string; readonly fields: readonly (readonly [string, string])[] }[];
  readonly moreReaders: string | null;
  readonly previous: ItemAt | null;
  readonly next: ItemAt | null;
  /** The same of whatever kind its row holds, as `nth` counts them. */
  readonly inRow: { readonly previous: ItemAt | null; readonly next: ItemAt | null };
  /** Whether an item of its kind's row may start before it, and after it, past the window's items,
   * by the record's overview or the pass's tally: where previous or next is null, whether it may
   * still find one. */
  readonly beyond: { readonly previous: boolean; readonly next: boolean };
  /** Its readers, previous and next are still being read. */
  readonly reading: boolean;
  /** Read from a window decoded ahead of the pass, which knows nothing before that window: once the
   * pass has come to it, the item can say more. */
  readonly provisional: boolean;
  /** What the tab shows, as lines of text. */
  readonly text: string;
}

/** A key with the place of its analysis, where several may hold it. */
export interface PlacedKey extends ItemKey {
  readonly analysis?: number;
}

/** What the rows of a search have in common that a view may narrow it to: errors that say the same,
 * what a find found of one kind of an analysis, or its notes. */
export type GroupKey = "notes" | { readonly words: string } | { readonly kind: { readonly analysis: number; readonly kind: number } };

/** The errors a reader expects, by names that hold for the next bind too: a page keeps them as they
 * come. */
export type Expected = readonly ({ readonly words: string } | { readonly kind: { readonly analysis: string; readonly kind: string } })[];

/** What narrows a search's rows. */
export interface Narrowed {
  readonly group: GroupKey | null;
}

/** The rows a list has: part `n` of a decoder's, its text in rows of `columns` characters at most, or
 * what a search found, as `narrowed` leaves it. */
export type RowsOf = { readonly list: { readonly n: number; readonly columns: number } } | { readonly found: { readonly errors: boolean; readonly narrowed: Narrowed } };

/** What a list's small traces cover: how much before the start of each row's item, and how much in
 * all, in ticks. */
export type TraceStretch = readonly [before: number, length: number];

/** An entry of a view's foot, and how many there are of what it opens: null where nobody counts
 * them, `widest` what the count may come to say, and whether it still `grows`. */
export interface FootEntry {
  readonly opens: "find" | "errors" | "decoder" | "notes";
  readonly analysis: number | null;
  readonly name: string;
  /** What a single one is called, where that is another word. */
  readonly one: string | null;
  readonly count: { readonly says: string; readonly widest: string; readonly grows: boolean } | null;
  /** Whether its list is of lines of text. */
  readonly text: boolean;
}

/** What a page's own things have in what was typed: the texts it matches, by their places, and the
 * time it writes, in ticks. */
export interface TypedOf {
  readonly matched: readonly number[];
  readonly time: number | null;
}

export type ListRow = ListPage["rows"][number];

export interface ListPage {
  readonly stretch: TraceStretch;
  /** The line naming each column, as Copy writes it first. */
  readonly header: string;
  /** The row of the item asked about, where the list holds it. */
  readonly row: number | null;
  readonly rows: readonly {
    readonly key: ItemKey;
    readonly time: string;
    /** The row as the List's Copy writes it: its start in milliseconds as a plain number, then
     * its kind where the list names it, its label and its mark, tab-separated. */
    readonly tabbed: string;
    /** Its kind's name, where the list names each row's kind. */
    readonly kind: string | null;
    readonly label: string;
    readonly condition: boolean;
    readonly line: string;
    readonly start: number;
    readonly end: number | null;
    readonly frameEnd: number;
  }[];
}

/** A row that is an item, with the citation that names it and, among errors, the group it is of. */
export type FoundRow = ListRow & { readonly analysis: number; readonly citation: string; readonly error: ErrorOf | null };

/** Rows of a search, each an item with the place of its analysis, or a note by its place among those
 * the find was given: `says` is why it looked no further, where it fell short. */
export interface FoundPage {
  readonly reading: boolean;
  /** Null until it has rows to settle it by. */
  readonly stretch: TraceStretch | null;
  readonly total: number;
  /** Why it shows no rows, where it shows none. */
  readonly says: string | null;
  /** The line naming each column, as Copy writes it first; null while the store is being read. */
  readonly header: string | null;
  /** The row of the item asked about, where the list holds it. */
  readonly row: number | null;
  /** What a find has found and how far it is, over its rows. */
  readonly line: string | null;
  /** Whether it looks no further: the line then stays as it is. */
  readonly over: boolean;
  /** What its rows may be narrowed to, the largest first, each with how many it has of them all.
   * Then the errors a reader expects, which have no rows. */
  readonly groups: readonly { readonly of: GroupKey; readonly count: number; readonly expected: boolean }[];
  readonly rows: readonly (FoundRow | { readonly note: number })[];
}

export interface TextPage {
  readonly stretch: TraceStretch;
  /** Each line's items once, with their spans and whether their text is in doubt, as a byte's whose
   * parity is wrong is, and each character's item by its place among them. */
  readonly lines: readonly {
    readonly start: number;
    readonly time: string;
    readonly text: string;
    readonly items: readonly {
      readonly key: ItemKey;
      readonly start: number | null;
      readonly end: number | null;
      readonly frameEnd: number | null;
      readonly doubted: boolean;
    }[];
    readonly from: readonly number[];
  }[];
}

/** The item a citation names: its analysis, key and anchor on the axis, and the item in full where
 * the window last asked for holds it, else why not and the window to show, [start, end] on the
 * axis, for the decode to hold it there; or only why, where it names none of the analyses
 * bound. */
export type Cited =
  | {
      readonly analysis: number;
      readonly key: ItemKey;
      readonly anchor: number;
      readonly selected: Selected | null;
      readonly why: string | null;
      readonly window: readonly [number, number] | null;
    }
  | { readonly analysis?: undefined; readonly why: string };

/** The reads made for a recording, by every session sharing its bytes: fetched ahead in parallel,
 * and read synchronously where nothing fetched ahead held them. */
export interface Fetched {
  readonly ahead: { readonly requests: number; readonly bytes: number };
  readonly sync: { readonly requests: number; readonly bytes: number };
  /** The server sent the whole file. */
  readonly whole: boolean;
  /** About the bytes of the blocks and index pages decoded from it, which its sessions share. */
  readonly decoded: number;
  /** The last window answered: the time its plan took to fetch, then to derive and answer, and
   * what it fetched ahead. */
  readonly lastWindow: { readonly fetchMs: number; readonly deriveMs: number; readonly ahead: { readonly requests: number; readonly bytes: number } } | null;
}
