// Whether the mouse moved, or the page did under it: a browser has the mouse enter what comes to
// lie under it as the page scrolls too.

let [x, y] = [NaN, NaN];

document.addEventListener("pointermove", (e) => e.pointerType === "mouse" && ([x, y] = [e.clientX, e.clientY]), { capture: true, passive: true });

/** Whether `e` came to the mouse, which is where it was before. */
export const mouseRests = (e: PointerEvent): boolean => e.pointerType === "mouse" && e.clientX === x && e.clientY === y;
