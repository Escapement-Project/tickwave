// A note written on an open view's card, as a reader writes it: its form there, its ends, which are
// the view's cursors, and the way in, Note in the view's corner.

import { expect, type Locator, type Page } from "@playwright/test";
import { notesBeside } from "./lists.ts";
import { details } from "./shelf.ts";

/** The part of the form a reader presses, by its key: add, cancel, more, names, yes, no, `paint
 * <role>`, new-role, `figure <what>`. */
export const press = (view: Locator, key: string) => details(view).locator(`.of-form [data-key="${key}"]`);
export const form = (view: Locator) => details(view).locator(".what.of-form");
export const label = (view: Locator) => form(view).getByLabel("What happens here");
export const text = (view: Locator) => form(view).getByLabel("More, if it needs more");
export const kind = (view: Locator) => form(view).getByLabel("Kind");
export const id = (view: Locator) => form(view).getByLabel("id, for a link to it");
export const channel = (view: Locator, name: string) => form(view).getByRole("checkbox", { name, exact: true });
/** The figures a note states of its own: a line each, its name and what it is, and an empty one last. */
export const figures = (view: Locator) => form(view).locator(".stated > div");
export const figureName = (line: Locator) => line.getByLabel("The figure's name");
export const figureIs = (line: Locator) => line.getByLabel("What it is");
/** Who the role is that the note adds, and the looks to choose its own from. */
export const newRole = (view: Locator) => form(view).getByLabel("Who it is");
export const looks = (view: Locator) => form(view).getByRole("radiogroup", { name: "How it is drawn" }).getByRole("radio");
/** Why the note isn't taken, or what is asked before it is let go. */
export const wrong = (view: Locator) => details(view).locator(".of-form [role=alert]");
export const asks = (view: Locator) => details(view).locator(".ask:visible");
/** What the card says of the note's ends, and for the time of one that has no place yet. */
export const ends = (view: Locator) => details(view).locator(".of-form .ends");
export const UNPLACED = "click where it happens";

/** Puts A and B, the ends of the note being written, about the window's middle. */
export const spread = (view: Locator): Promise<void> =>
  view.evaluate((v) => {
    const at = v as unknown as { window: { start: number; end: number }; cursors: { a: number; b: number } };
    const { start, end } = at.window;
    at.cursors = { a: Math.round(start + (end - start) * 0.42), b: Math.round(start + (end - start) * 0.58) };
  });

/** Types `time` as the end `which` of the note, in its cursor's flag. */
export async function typeEnd(view: Locator, which: "A" | "B", time: string): Promise<void> {
  const field = view.getByLabel(`Time of cursor ${which}`);
  await field.fill(time);
  await field.press("Enter");
}

/** Has the note's form put it into the file, and waits for that. */
export async function put(view: Locator): Promise<void> {
  await press(view, "add").click();
  await expect(form(view)).toBeHidden();
}

/** Note, in the view's corner. */
export const noteButton = (view: Locator) => view.locator('[part~="note-button"]');

/** A note labelled `says`, from A to B or at A, else about the window's middle. */
export async function addNote(view: Locator, says: string): Promise<void> {
  await noteButton(view).click();
  if ((await ends(view).textContent()) === UNPLACED) await spread(view);
  await label(view).fill(says);
  await put(view);
}

/** On the Open page, the form on note `id`, from the notes listed there. */
export async function editNote(page: Page, view: Locator, id: string): Promise<void> {
  await notesBeside(page);
  await page.locator("#notes .pick .what", { hasText: new RegExp(`^${id}( |$)`) }).click();
  await expect(details(view)).toContainText(id);
  await details(view).getByRole("button", { name: "Change the note" }).click();
  await expect(label(view)).toBeFocused();
}
