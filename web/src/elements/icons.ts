// The marks the view's corner, foot and lists stand beside their words, drawn in the text's colour.

const PATHS = {
  find: "M7 2.5a4.5 4.5 0 1 0 0 9a4.5 4.5 0 0 0 0-9zM10.4 10.4 14 14",
  errors: "M4 4l8 8M12 4l-8 8",
  close: "M4 4l8 8M12 4l-8 8",
  stopped: "M8 2.2a5.8 5.8 0 1 0 0 11.6A5.8 5.8 0 0 0 8 2.2zM5.2 8h5.6",
  notes: "M2.5 3h11v7.5H8.2L5 13.4v-2.9H2.5z",
  marks: "M1.8 5.5h12.4v5H1.8zM4.9 5.5v2M8 5.5v2.8M11.1 5.5v2",
  pairs: "M8 4.4a4.9 4.9 0 1 0 0 9.8a4.9 4.9 0 0 0 0-9.8zM6.2 1.8h3.6M8 1.8v2.6M8 6.8v2.6l1.7 1.1M12.3 3.9l.9.9",
  cut: "M5.4 5.2 13 12.6M5.4 10.8 13 3.4M4 6a1.9 1.9 0 1 0 0-3.8A1.9 1.9 0 0 0 4 6zM4 13.8A1.9 1.9 0 1 0 4 10a1.9 1.9 0 0 0 0 3.8z",
  i2c: "M1.5 6.5H4v-4h3.5v4H11v-4h3.5M1.5 13.5h5.2v-4h5v4h2.8",
  spi: "M4.8 2.8h6.4v10.4H4.8zM2.2 5.2h2.6M2.2 8h2.6M2.2 10.8h2.6M11.2 5.2h2.6M11.2 8h2.6M11.2 10.8h2.6",
  console: "M2.8 4 6.5 7.8 2.8 11.6M8 12h5.2",
  port: "M1.8 8h3.4M10.8 8h3.4M8 5.2a2.8 2.8 0 1 0 0 5.6a2.8 2.8 0 0 0 0-5.6z",
  scan: "M2 5.2h9.4M8.8 2.6l2.6 2.6-2.6 2.6M14 10.8H4.6M7.2 8.2l-2.6 2.6 2.6 2.6",
  mem: "M3 2.5h10v11H3zM3 6.2h10M3 9.8h10M6.4 2.5v11",
  stack: "M8 2.2 14 5.2 8 8.2 2 5.2zM2.4 8 8 10.8 13.6 8M2.4 10.8 8 13.6l5.6-2.8",
  wave: "M1.5 11.5H5v-7h5v7h4.5",
  clock: "M8 2.2a5.8 5.8 0 1 0 0 11.6A5.8 5.8 0 0 0 8 2.2zM8 5v3.2l2.2 1.4",
  sliders: "M2 5h6M12.5 5H14M2 11h1.5M8 11h6M10.2 6.9a1.9 1.9 0 1 0 0-3.8a1.9 1.9 0 0 0 0 3.8zM5.8 12.9a1.9 1.9 0 1 0 0-3.8a1.9 1.9 0 0 0 0 3.8z",
  setup: "M2 4.5h6M11 4.5h3M2 11.5h3M8 11.5h6M9.5 2.8v3.4M6.5 9.8v3.4",
  copy: "M5.5 5.5h8v8h-8zM10.5 5.5v-3h-8v8h3",
  save: "M8 2.2v7.6M4.8 6.8 8 10l3.2-3.2M2.8 13.4h10.4",
  order: "M2.5 4h11M2.5 8h7.5M2.5 12h4",
  text: "M3 4.6V3h10v1.6M8 3v10M6 13h4",
  left: "M9.8 4 6 8l3.8 4",
  right: "M6.2 4 10 8l-3.8 4",
  down: "M4 6.2 8 10l4-3.8",
  plus: "M8 3v10M3 8h10",
  up: "M8 13V3.4M4 7.2 8 3.2l4 4",
  slope: "M1 13H4.5L11.5 3H15",
  lower: "M8 3v9.6M4 8.8l4 4 4-4",
  pin: "M5 2.2h6M6 2.2v4.6L4 9.6h8l-2-2.8V2.2M8 9.6v4.2",
  addnote: "M2.5 3h11v7.5H8.2L5 13.4v-2.9H2.5zM8 4.8v3.9M6 6.75h4",
  edit: "M3 13l.8-3.2L10.6 3 13 5.4l-6.8 6.8zM9.3 4.3l2.4 2.4",
  bin: "M3 4.5h10M6.4 4.5V2.9h3.2v1.6M4.4 4.5l.6 9h6l.6-9",
  expected: "M4.8 4.8l6.4 6.4M11.2 4.8l-6.4 6.4M1.8 8h12.4",
  back: "M13 8H3M7 4 3 8l4 4",
  forward: "M3 8h10M9 4l4 4-4 4",
  undo: "M6 3.2 3 6.2l3 3M3 6.2h6.4a3.7 3.7 0 0 1 0 7.4H6",
  redo: "M10 3.2l3 3-3 3M13 6.2H6.6a3.7 3.7 0 0 0 0 7.4H10",
  reset: "M3 2.6v3.2h3.2M3.2 5.6a5.4 5.4 0 1 1-.6 3.2",
  whole: "M2 3v10M14 3v10M4.5 8h7M6.7 5.7 4.4 8l2.3 2.3M9.3 5.7 11.6 8l-2.3 2.3",
  fold: "M1.5 12h4V4h5v8h4M1.5 12h5.6V4h1.8v8h5.6",
  send: "M8 10V2M5 4.8 8 1.9l3 2.9M4.8 7.2H3v6.6h10V7.2h-1.8",
  link: "M6.6 9.4a2.7 2.7 0 0 0 3.8 0l2.4-2.4A2.7 2.7 0 0 0 9 3.2L7.9 4.3M9.4 6.6a2.7 2.7 0 0 0-3.8 0L3.2 9A2.7 2.7 0 0 0 7 12.8l1.1-1.1",
  file: "M4 1.8h5.4L12.8 5v9.2H4zM9.2 1.8V5.2h3.6",
  ready: "M3 8.4 6.4 12 13 4.4",
  scale: "M3 2.2h10M3 13.8h10M8 4.4v7.2M5.8 6.4 8 4.2l2.2 2.2M5.8 9.6 8 11.8l2.2-2.2",
  lengths: "M2 13.5h12M3.2 10h.01M6 9.6h.01M8.6 10.2h.01M10.6 4h.01M13 9.8h.01",
  move: "M1.8 8h12.4M4.6 5.2 1.8 8l2.8 2.8M11.4 5.2 14.2 8l-2.8 2.8",
  hide: "M2 8c1.8-2.8 3.8-4.2 6-4.2s4.2 1.4 6 4.2c-1.8 2.8-3.8 4.2-6 4.2S3.8 10.8 2 8zM3 13.4 13 2.6",
  together: "M1.5 12H5V4h6v8h3.5M1.5 8h1.3M7.4 8h1.3M13.2 8h1.3",
  apart: "M2 2.5h12M2 13.5h12M8 5v6M6 6.8 8 4.8l2 2M6 9.2l2 2 2-2",
  taller: "M2 2.5h12M8 5.2v8M5.2 10.4 8 13.2l2.8-2.8",
  shorter: "M2 2.5h12M8 13.4V5.6M5.2 8.4 8 5.6l2.8 2.8",
  join: "M2 3.5h12M2 6.8h12M4.5 12h7M8 8.5v7",
  worked: "M2 4.5h4M4 2.5v4M10 4.5h4M2.5 10.1l3 3M5.5 10.1l-3 3M10 10.4h4M10 12.8h4",
  keyboard: "M1.8 4h12.4v8H1.8zM4.6 6.8h.01M8 6.8h.01M11.4 6.8h.01M5.2 9.5h5.6",
  levels: "M1 12h4V4h5v8h5",
} as const;

/** A finer line, dashed, across one. */
const DASHED: Partial<Record<keyof typeof PATHS, string>> = { levels: "M1 8h14" };

export type IconName = keyof typeof PATHS;

export const ICON_CSS = `.ic { flex: none; width: 16px; height: 16px; fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; }
`;

const SVG = "http://www.w3.org/2000/svg";

export function icon(name: IconName): SVGSVGElement {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.setAttribute("aria-hidden", "true");
  svg.classList.add("ic");
  const path = (d: string) => {
    const p = document.createElementNS(SVG, "path");
    p.setAttribute("d", d);
    svg.append(p);
    return p;
  };
  path(PATHS[name]);
  const dashed = DASHED[name];
  if (dashed) {
    const line = path(dashed);
    for (const [of, is] of [["stroke-dasharray", "2 2"], ["stroke-width", "1"], ["stroke-linecap", "butt"]]) line.setAttribute(of, is);
  }
  return svg;
}

const DECODERS: Readonly<Record<string, IconName>> = { i2c: "i2c", smbus: "i2c", spi: "spi", uart: "console", swd: "port", jtag: "scan", cjtag: "scan", "mem-ap": "mem", flash: "mem" };

/** The mark of a decoder, by its name: one of its own, else whether it reads a wire or another
 * decoder. */
export const decoderIcon = (decoder: string, reads: boolean): IconName => DECODERS[decoder] ?? (reads ? "stack" : "wave");

/** A button that is its mark, named for assistive tech and on hover. */
export function iconButton(name: IconName, says: string, key: string, press: () => void): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "sq";
  b.dataset.key = key;
  b.title = says;
  b.setAttribute("aria-label", says);
  b.append(icon(name));
  b.addEventListener("click", press);
  return b;
}
