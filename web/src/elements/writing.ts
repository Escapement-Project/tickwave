// What a page that keeps a sidecar gives a view so that a reader can write notes on its card: the
// view has the form, whose ends are its cursors, and the page the file. The two are built into
// different modules, so they meet through a registered symbol rather than a public member. Not for
// pages.

import type { Expected } from "../decode/protocol.ts";
import type { Role } from "../roles.ts";

/** `view[WRITING](writer)`: a reader can write notes, which go to `writer`; with null, no more. */
export const WRITING: unique symbol = Symbol.for("tickwave-view/writing/1");

/** A note as its form has it, an empty word for none. */
export interface WrittenNote {
  readonly id: string;
  /** Its ends in ticks, where the view draws them; `end` is null for a point. */
  readonly start: number;
  readonly end: number | null;
  /** None for every channel. */
  readonly channels: readonly string[];
  readonly label: string;
  readonly kind: string;
  readonly text: string;
  readonly paint: string;
  /** The role `paint` names, where the file is to have it with the note. */
  readonly role: Role | null;
  readonly measure: { readonly channel: string; readonly what: string } | null;
  /** The figures it states of its own, by name. */
  readonly values: Readonly<Record<string, string>>;
  /** The annotation or the decoded item it names, which its ends and its channels are then of, and
   * what else it leaves empty. */
  readonly ref: string | null;
}

export interface NoteWriter {
  /** The measure note `id` has in the file, once that is read: a later version's too, which the
   * view leaves out. */
  measure(id: string): WrittenNote["measure"];
  /** Puts `note` in the file: a new one, or what the reader changed of `was`. Null once it is
   * there, else why it can't be, as lines. */
  put(note: WrittenNote, was: WrittenNote | null): Promise<readonly string[] | null>;
  /** Whether note `id`, which a program wrote, can be taken out. */
  removes(id: string): boolean;
  /** Takes note `id` out of the file, as `put` puts one in. */
  remove(id: string): Promise<readonly string[] | null>;
  /** Puts in the file that the reader expects the errors `all` and no others: whether it took them.
   * Where it didn't, the page says why. */
  expects(all: Expected): Promise<boolean>;
  /** Whether note `id` is only on the page yet, in no file another page could read. */
  added(id: string): boolean;
  /** Has the file say that channel `from`, with those it shares a row with, stands in the row of `onto`,
   * or without one that `from` has a row of its own again: gives what takes that back, or null where
   * the file didn't take it, and the page says why. Null where the file keeps no rows. */
  readonly share: ((from: string, onto: string | null) => Promise<(() => void) | null>) | null;
}

export interface NoteWriting {
  /** Whether a note is being written that would be lost with the view. */
  readonly unfinished: boolean;
  /** Begins a note: from A to B or at A alone, else about the item selected, else with no place yet. */
  write(): void;
  /** Shows note `id` on its card. */
  read(id: string): void;
  /** Leaves out the programs' notes `ids` and no others: the page took them out, and the files that
   * the view reads still have them. */
  without(ids: readonly string[]): void;
}
