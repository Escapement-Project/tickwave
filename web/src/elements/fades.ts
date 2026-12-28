// A box scrolled sideways fades at each edge past which there is more of it.

/** How far in from the edge, CSS px. */
export const FADE = 32;

export const FADES_CSS = `
.fades:is(.before, .after) { mask-image: linear-gradient(to right, transparent, #000 var(--before, 0px)), linear-gradient(to left, transparent, #000 var(--after, 0px)); mask-composite: intersect; }
.fades.before { --before: ${FADE}px; }
.fades.after { --after: ${FADE}px; }
`;

/** Says of `box` where there is more, as it is `scrolled` and can be, or as it says itself. */
export function fade(box: HTMLElement, scrolled = box.scrollLeft, most = box.scrollWidth - box.clientWidth): void {
  box.classList.toggle("before", most > 1 && scrolled > 1);
  box.classList.toggle("after", scrolled < most - 1);
}
