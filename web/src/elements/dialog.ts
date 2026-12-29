// The look of a dialog that stands over a view and takes the keys until it shuts.

// Its top fixed, so nothing in it moves as what it holds grows or shrinks. Narrower than 320 px
// inside, as on a phone of 320, a label has too little room beside its control and goes over it.
export const DIALOG_CSS = `
.modal { box-sizing: border-box; width: min(34em, calc(100vw - 32px)); max-width: calc(100vw - 32px); container-type: inline-size;
  max-height: calc(100vh - max(16px, 8vh) - 16px); overflow: auto; overscroll-behavior: contain;
  margin: max(16px, 8vh) auto auto; padding: 12px 16px;
  border: 1px solid var(--hair, GrayText); border-radius: 8px; background: var(--raised, var(--page, Canvas));
  color: var(--ink, CanvasText); font: 13px/18px var(--font-text, system-ui, sans-serif); }
/* Not ink, which would brighten a dark page. */
.modal::backdrop { background: rgba(0, 0, 0, 0.3); }
.modal .title { font-weight: 600; margin-bottom: 4px; }
.modal .quiet { color: var(--ink-2, GrayText); }
/* A long label wraps before it takes a dropdown's room. */
.modal .grid { display: grid; grid-template-columns: fit-content(max(9em, 36%)) minmax(0, 1fr); gap: 4px 12px; align-items: baseline;
  margin: 6px 0; }
@container (width < 320px) { .modal .grid { grid-template-columns: minmax(0, 1fr); } }
.modal select, .modal input { font: inherit; max-width: 100%; box-sizing: border-box; }
.modal input[type=text] { font-family: var(--font-figures, ui-monospace, monospace); font-variant-numeric: tabular-nums;
  padding: 2px 4px; border: 1px solid var(--rule, GrayText); border-radius: 4px; background: var(--page, Canvas); color: inherit; }
.modal :focus-visible { outline: var(--focus-width, 2px) solid var(--ink, CanvasText); outline-offset: 1px; }
/* One line whatever it says, so a refusal moves nothing. */
.modal .status { min-height: 18px; color: var(--ink-2, GrayText); overflow-wrap: anywhere; }
.modal .buttons { display: flex; gap: 6px; justify-content: flex-end; padding-top: 6px; }
.modal .buttons + .status { min-height: 0; }
.modal .buttons + .status:not(:empty) { padding-top: 6px; }
`;
