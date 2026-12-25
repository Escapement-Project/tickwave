// The fonts the tests of lines' heights give an element: its text's, and for its figures one whose
// line is taller than the text's, as a host page's may be, made of a font the site serves, so that it
// is there on any machine.

import { readFileSync } from "node:fs";
import type { Page } from "@playwright/test";

/** The element's font tokens, for its style attribute. */
export const FONTS = "--font-text: 'DejaVu Sans', sans-serif; --font-figures: 'Tall figures', serif";

/** Gives each page `page` opens from here on the figures' font, there before an element lays itself
 * out: an element keeps no room again for a font that comes later. */
export async function addTall(page: Page): Promise<void> {
  await page.addInitScript((font) => {
    const bytes = Uint8Array.from(atob(font), (c) => c.charCodeAt(0));
    document.fonts.add(new FontFace("Tall figures", bytes, { ascentOverride: "160%" }));
  }, readFileSync("../site/fonts/martian-mono.woff2", "base64"));
}
