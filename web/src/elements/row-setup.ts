// What a reader sets rows up with in a view with the full tools: `+ Row` under them and what it
// drops down, a decoder's sheet at its name (decoders.ts), and in a recording that is saved a
// channel's (channel-form.ts).

import { loadDecoders, rank } from "../decode/client.ts";
import type { Plot } from "../render/plot.ts";
import type { Track } from "../render/track.ts";
import type { Loaded } from "./base.ts";
import { ChannelForm, fitWords, lengthsWords, takeOut, type ChannelRow } from "./channel-form.ts";
import { takesOff } from "./decoder-form.ts";
import { DecoderSheet } from "./decoders.ts";
import type { Decoding } from "./decoding.ts";
import { el } from "./dom.ts";
import { byFinger } from "./finger.ts";
import type { Hidden } from "./hidden.ts";
import { icon } from "./icons.ts";
import type { DigitalRows, LevelsForm } from "./levels-form.ts";
import type { LengthRows } from "./length-rows.ts";
import type { MenuItem } from "./menu.ts";
import { hides, placeEntries } from "./row-place.ts";
import { foldWords, type RowsList } from "./rows-list.ts";
import type { Sharing } from "./sharing.ts";
import type { Entry } from "./sheet.ts";
import { tr } from "../tr.ts";

export interface RowSetupHost {
  readonly root: ShadowRoot;
  readonly plot: Plot;
  readonly rows: RowsList;
  /** The channels without a row, by name, and the decoders, by id. */
  readonly hidden: Hidden;
  readonly hiddenDecoders: Hidden;
  readonly lengths: LengthRows;
  readonly sharing: Sharing;
  levels(): LevelsForm | null;
  readonly decoding: Decoding;
  loaded(): Loaded | null;
  /** What has the reader name channel `c`, where the page writes the names; else null. */
  rename(c: number): (() => void) | null;
  /** The whole recording, in ticks. */
  whole(): readonly [number, number];
  /** Whether row `row`'s scale is less than the whole; null where the reader can't set it. */
  zoomed(row: number): boolean | null;
  fit(row: number, on: boolean): void;
  /** What makes row `row` taller (1) or shorter (-1); null at its end. */
  sizes(row: number, by: 1 | -1): (() => void) | null;
  /** What lays every rise of channel `c` over the others, or every fall where the edge nearest the
   * plot's `x` is one; null for nothing. */
  lay(c: number, x: number | null): MenuItem | null;
  /** Whether the list of what analysis `id` found is in sight, and a press on its entry. */
  listed(id: string): boolean;
  pressList(id: string): void;
  fail(e: unknown): void;
}

/** The rows a page can add. */
export interface PageRows {
  /** The focus goes back to `opener` once what one of them opens is shut. */
  entries(opener: HTMLElement): readonly Entry[];
  /** Puts away what one of them opened; false where nothing is open. */
  shut(): boolean;
  /** Takes channel `name` out, which is worked out from others; null for any other. */
  remove(name: string): (() => void) | null;
  /** What makes digital channels from analog ones; null where the page makes none. */
  digital(): DigitalRows | null;
}

export class RowSetup {
  readonly addRow = el("button", "add-row", tr("Row"));
  readonly decoders: DecoderSheet;
  readonly #channel: ChannelForm;
  readonly #host: RowSetupHost;
  page: PageRows | null = null;

  constructor(host: RowSetupHost) {
    this.#host = host;
    const { plot, decoding, rows, hidden, hiddenDecoders } = host;
    const pictured = () => {
      const l = host.loaded();
      return l && plot.palette && { source: l.source, info: l.info, palette: plot.palette };
    };
    this.decoders = new DecoderSheet({
      decoding: () => ({ analyses: decoding.decode?.analyses ?? null, aliases: decoding.decode?.aliases ?? null, progress: decoding.decode?.progress ?? [] }),
      change: async (c) => {
        const ids = () => new Set(decoding.decode?.analyses?.analyses.map((a) => a.id));
        const was = ids();
        await decoding.readerChange((d) => d.change(c));
        // One put on has its row, and one taken off leaves nothing hidden for the next of its id.
        const now = ids();
        const other = [...was, ...now].filter((id) => was.has(id) !== now.has(id));
        if (other.length > 0) hiddenDecoders.show(...other);
      },
      cannot: () => decoding.cannot,
      rank,
      load: loadDecoders,
      names: plot.names,
      hidden: () => hidden.names,
      show: (...names) => hidden.show(...names),
      hiddenDecoders: () => {
        const ids = hiddenDecoders.names;
        return decoding.decode?.analyses?.analyses.filter((a) => ids.includes(a.id)) ?? [];
      },
      showDecoder: (id) => hiddenDecoders.show(id),
      more: () => this.page?.entries(this.addRow) ?? [],
      tabled: (id) => decoding.decode?.tabled.has(id) === true,
      pictured,
      window: () => [Math.floor(plot.target.start), Math.ceil(plot.target.end)],
      place: (k) => rows.placeOf({ analysis: k }),
      hide: (k) => {
        this.decoders.close();
        hiddenDecoders.hide(decoding.decode!.analyses!.analyses[k].id);
      },
      recording: () => host.loaded()?.source ?? null,
      fail: (e) => host.fail(e),
    });
    this.#channel = new ChannelForm({
      row: (c) => this.#rowOf(c),
      wholeName: (c) => plot.wholeName(c),
      shownName: (c) => plot.shownName(c),
      edges: async (c) => {
        const l = host.loaded()!;
        return (await l.source.edgeCount?.(l.info.channels.indexOf(c), ...host.whole())) ?? null;
      },
      pictured,
      whole: () => host.whole(),
      fail: (e) => host.fail(e),
    });
    const { addRow } = this;
    addRow.type = "button";
    const said = { part: "button add-row", title: tr("A decoder, a hidden channel, or another row"), "aria-haspopup": "dialog", "aria-expanded": "false" };
    for (const [name, value] of Object.entries(said)) addRow.setAttribute(name, value);
    addRow.prepend(icon("plus"));
    addRow.addEventListener("click", () => {
      if (!this.page?.shut()) decoding.addRow(() => addRow);
    });
    host.root.append(this.decoders.el, this.#channel.el);
  }

  /** Drops down the sheet of channel `c`, or puts it away. */
  openChannel(c: number, opener: () => HTMLElement): void {
    this.#channel.toggle(c, opener);
  }

  /** The rows are laid out again, or the window moved. */
  follow(): void {
    this.decoders.follow();
    this.#channel.refresh();
  }

  #rowAt(c: number): number {
    return this.#host.plot.layout?.rows.findIndex((r) => r.track.index === c || r.overlay?.traces.some((t) => t.track.index === c)) ?? -1;
  }

  #tracksOf(row: number): readonly Track[] {
    const r = this.#host.plot.layout!.rows[row];
    return r.overlay ? r.overlay.traces.map((t) => t.track) : [r.track];
  }

  /** What opens the form of two levels on `track`'s channel; none for one it isn't for. */
  #levelsOf({ index, channel }: Track): ChannelRow["levels"] {
    const levels = this.#host.levels();
    if (!levels?.can(index)) return [];
    const run = () => levels.open(index);
    if (channel.kind !== "analog") return [{ label: tr("Change its levels…"), run }];
    const { shown, whole } = this.#host.plot.names.of(channel.name);
    return [{ label: tr("Digital from {name}…", { name: shown }), whole: tr("Digital from {name}…", { name: whole }), run }];
  }

  #rowOf(c: number): ChannelRow | null {
    const at = this.#rowAt(c);
    if (at < 0) return null;
    const { plot, rows, hidden, lengths, sharing } = this.#host;
    const tracks = this.#tracksOf(at);
    const channels = tracks.map((t) => t.channel);
    const row = plot.layout!.rows[at];
    return {
      name: plot.rowName(row),
      channels,
      zoomed: this.#host.zoomed(at),
      fit: (on) => this.#host.fit(this.#rowAt(c), on),
      lengths: channels.length === 1 && lengths.can(c) ? { on: lengths.channels.has(c), show: (on) => lengths.show(c, on) } : null,
      place: rows.placeOf({ channel: row.track.index }),
      size: byFinger() ? { taller: this.#host.sizes(at, 1), shorter: this.#host.sizes(at, -1) } : null,
      shares: sharing.offers(at),
      levels: tracks.flatMap((t) => this.#levelsOf(t)),
      lay: this.#host.lay(c, null),
      hide: channels.length < plot.tracks.length ? () => hidden.hide(...channels.map((x) => x.name)) : null,
      // The overlay of a row that several share names each.
      remove: channels.length === 1 ? (this.page?.remove(channels[0].name) ?? null) : null,
    };
  }

  /** What the row of analysis `k` has, under its name. */
  menuOfDecoder(k: number): readonly MenuItem[] {
    const { decoding, rows, hiddenDecoders, listed, pressList } = this.#host;
    const { id, label } = decoding.decode!.analyses!.analyses[k];
    const fold = rows.foldOf(k);
    return [
      { label: tr("Settings…"), of: label, run: () => this.decoders.openEdit(k, () => rows.nameOf(k)) },
      ...(fold ? [{ label: foldWords(fold.open), run: () => fold.turn() }] : []),
      { label: listed(id) ? tr("Shut its list") : tr("List what it found"), run: () => pressList(id) },
      ...placeEntries(rows.placeOf({ analysis: k }), () => {}),
      hides(() => hiddenDecoders.hide(id)),
      { ...takesOff(label), run: () => void this.decoders.change({ remove: id }) },
    ];
  }

  /** What the row of channel `c` has, asked for at its name. */
  menuOfChannel(c: number): readonly MenuItem[] {
    const at = this.#rowAt(c);
    return at < 0 ? [] : this.menuOf(at, null);
  }

  /** What a right click on row `row` of the plot at its `x`, null for its name, has under that. */
  menuOf(row: number, x: number | null): readonly MenuItem[] {
    const { index } = this.#host.plot.layout!.rows[row].track;
    const r = this.#rowOf(index);
    if (!r) return [];
    const { hide } = r;
    const items: MenuItem[] = [];
    const rename = this.#host.rename(index);
    if (rename) items.push({ label: tr("Rename…"), run: rename });
    if (r.zoomed !== null) items.push({ label: fitWords(r.zoomed), run: () => r.fit(!r.zoomed) });
    const { lengths } = r;
    if (lengths) items.push({ label: lengthsWords(lengths.on), run: () => lengths.show(!lengths.on) });
    items.push(...r.levels.map((l) => ({ ...l, made: (e: HTMLElement) => e.append(icon("levels")) })));
    items.push(...r.shares.map(({ label, whole, run }) => ({ label, whole, run })));
    const lay = this.#host.lay(index, x);
    if (lay) items.push(lay);
    items.push(...placeEntries(r.place, () => {}));
    if (rename === null) items.push(hides(hide));
    if (r.remove) items.push({ ...takeOut(), run: r.remove });
    return items.map((item, i) => (i === 0 ? { ...item, of: r.name } : item));
  }
}
