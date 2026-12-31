// What the Open page's editor asks of a view before Save. The two are built into different modules,
// so they meet through a registered symbol rather than a public member. Not for pages.

/** `view[CHANGING]()` resolves once each of the reader's changes under way has fired its
 * `tickwave-recipe`, or was refused; null where none is. */
export const CHANGING: unique symbol = Symbol.for("tickwave-view/changing/1");
