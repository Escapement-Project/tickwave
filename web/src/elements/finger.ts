// What a finger can press, whatever each control's own size is for a mouse.

/** The least a finger presses, CSS pixels. */
export const FINGER_PX = 40;

/** Whether what points is a finger, as far as the page can tell. */
export const byFinger = (): boolean => matchMedia("(pointer: coarse)").matches;

/** Those that stay as high as their line of words, and reach over what is around them. */
const INLINE = ".link, .moment .more, .named .expects, .further button, .trace-name, .trace-out";

/** Those that are higher. */
const HIGHER = ".cell:not(.plain), .entries button";

/** One rule over all of the view's controls, so that a new one has the size without a word. */
export const FINGER_CSS = `
@media (pointer: coarse) {
  :is(button, select, input:not([type=checkbox], [type=radio], .time), .chip, .menu-list [role^=menuitem]):not(${INLINE}, ${HIGHER}) { min-height: ${FINGER_PX}px !important; }
  button:not(.chip, ${INLINE}) { min-width: ${FINGER_PX}px !important; }
  .list button.chip { padding-inline: 12px; }
  .list .l1 { min-height: ${FINGER_PX + 4}px; }
  .link, .moment .more, .named .expects { position: relative; }
  :is(.link, .moment .more, .named .expects, .further button)::after { content: ""; position: absolute; inset: -11px -6px; }
  /* Under a card's heading, over its cells. */
  .link::after { inset: -16px -6px -6px; z-index: 1; }
  /* One under another in a card, each has a line of its own height. */
  .card :is(.linked, .notes) { row-gap: 0; }
  .card :is(.linked, .notes) .link { min-height: ${FINGER_PX}px; }
  .card :is(.linked, .notes) .link::after { inset: 0 -6px; }
  .card .linked > span { align-items: center; }
  .card .notes .ic { top: calc(50% - 7px); }
}
`;
