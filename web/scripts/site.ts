// Builds tickwave's site into dist/site/, from site/ at the repository's root. Run from web/ after
// build.ts: node scripts/site.ts
//
// Every URL in the site is relative, as it is published under a subpath (/tickwave/), except the
// shared header's other places: they lead to the project's other pages, at the published site.

import * as esbuild from "esbuild";
import MarkdownIt from "markdown-it";
import anchor from "markdown-it-anchor";
import { execFileSync } from "node:child_process";
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, posix, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { codeHighlighter } from "./highlight.ts";

const web = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const repo = resolve(web, "..");
const site = join(repo, "site");
const out = join(web, "dist/site");

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, "docs"), { recursive: true });
mkdirSync(join(out, "fixtures"), { recursive: true });

// The elements, the converter page's worker and module, and the decode worker and module the Open
// page's views decode with, as build.ts made them.
for (const f of ["tickwave.js", "tickwave.css", "tickwave-worker.js", "tickwave.wasm", "tickwave-convert-worker.js", "tickwave-convert.wasm", "tickwave-decode-worker.js", "tickwave-decode.wasm"]) copyFileSync(join(web, "dist", f), join(out, f));

// The page script, which imports the elements from the tickwave.js beside it.
await esbuild.build({
  entryPoints: [join(site, "site.ts")],
  outfile: join(out, "site.js"),
  bundle: true,
  format: "esm",
  target: "es2022",
  minify: true,
  logLevel: "warning",
  plugins: [
    {
      name: "tickwave-beside",
      setup(b) {
        b.onResolve({ filter: /^tickwave$/ }, () => ({ path: "./tickwave.js", external: true }));
      },
    },
  ],
});

// The interactive figures of docs/how-it-works.html: their script, their styles, and what they draw
// (scripts/how-it-works.ts), which the script fetches from the folder beside it.
await esbuild.build({ entryPoints: [join(site, "how-it-works/main.ts")], outfile: join(out, "how-it-works.js"), bundle: true, format: "esm", target: "es2022", minify: true, logLevel: "warning" });
copyFileSync(join(site, "how-it-works/how-it-works.css"), join(out, "how-it-works.css"));
cpSync(join(site, "how-it-works/data"), join(out, "how-it-works"), { recursive: true });

// The design system's files, as copied into site/, and the site's own styles.
for (const f of ["tokens.css", "base.css", "doc.css", "face.js", "header.js", "copy.js", "doc.js", "search.js", "mark.js", "favicon-tickwave.ico", "card-tickwave.png", "site.css"]) copyFileSync(join(site, f), join(out, f));
cpSync(join(site, "fonts"), join(out, "fonts"), { recursive: true });
// The docs' figures (scripts/doc-figures.ts).
if (existsSync(join(site, "docs/img"))) cpSync(join(site, "docs/img"), join(out, "docs/img"), { recursive: true });

// The overview's and the viewer's examples: committed fixtures, and the SWD annotations made from one.
for (const f of ["identify-swd.tickwave", "identify-swd.annotations.toml", "session50-cut.tickwave"]) {
  copyFileSync(join(web, "fixtures", f), join(out, "fixtures", f));
}
execFileSync(process.execPath, ["scripts/swd-annotations.ts", "fixtures/identify-swd.tickwave", "--out", join(out, "fixtures/identify-swd.swd.jsonl")], { cwd: web });

/** A heading's id: its text, lower case, letters, digits and hyphens. The contents list uses it too. */
const slugify = (text: string) =>
  text
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s-]/gu, "")
    .replace(/\s+/g, "-");

// Every heading has an id; h2 to h4 end with the link to themselves (the site's design/README.md).
const selfLink = anchor.permalink.linkInsideHeader({
  symbol: "#",
  placement: "after",
  space: false,
  class: "anchor",
  renderAttrs: () => ({ "aria-label": "Link to this section" }),
});
const highlight = await codeHighlighter();
const md = new MarkdownIt({ html: false, linkify: false, typographer: false, highlight }).use(anchor, {
  slugify,
  permalink: (slug, opts, state, i) => {
    if (["h2", "h3", "h4"].includes(state.tokens[i].tag)) selfLink(slug, opts, state, i);
  },
});
type Token = ReturnType<typeof md.parse>[number];

// A diagram in Mermaid, which GitHub draws and the site doesn't: the site links to it there.
const fence = md.renderer.rules.fence!;
md.renderer.rules.fence = (tokens, i, options, env, self) => {
  if (tokens[i].info.trim() !== "mermaid") return fence(tokens, i, options, env, self);
  const source = (env as { source?: string } | undefined)?.source;
  if (!source) throw new Error("a Mermaid diagram outside a document of the repository's");
  return `<p class="diagram"><a href="${REPOSITORY}/blob/HEAD/${source}">The diagram here is drawn on GitHub, in ${md.utils.escapeHtml(source)}.</a></p>\n`;
};

// A paragraph that is only an image is a figure, its title the caption: the docs' screenshots and
// clips, which scripts/doc-figures.ts takes from the viewer. A `-day` image with a `-night` one
// beside it shows in the page's face; an image linked to an .mp4 is that clip's poster, and the clip
// plays where the reader starts it. Its WebPs are taken at FIGURE_SCALE pixels a CSS pixel
// (doc-figures.ts's SCALE). Any doc carries figures, from site/docs/img/ alone: its source names an
// image relative to its own file, as GitHub resolves it, and the page in docs/ gets it as img/….
// A still of an interactive figure, linked to that figure on the site, gives way there to the figure
// itself, site/how-it-works/<name>.html, and stands in for it where no script runs. Any doc can have
// one, anywhere in its text: site/how-it-works/README.md.
const FIGURE_SCALE = 3;
/** A WebP's size in pixels, from its header. */
function webpSize(file: string): { width: number; height: number } {
  const b = readFileSync(file);
  if (b.toString("ascii", 0, 4) !== "RIFF" || b.toString("ascii", 8, 12) !== "WEBP") throw new Error(`${file}: not a WebP`);
  const chunk = b.toString("ascii", 12, 16);
  if (chunk === "VP8X") return { width: 1 + b.readUIntLE(24, 3), height: 1 + b.readUIntLE(27, 3) };
  if (chunk === "VP8L") {
    const bits = b.readUInt32LE(21);
    return { width: 1 + (bits & 0x3fff), height: 1 + ((bits >>> 14) & 0x3fff) };
  }
  if (chunk === "VP8 ") return { width: b.readUInt16LE(26) & 0x3fff, height: b.readUInt16LE(28) & 0x3fff };
  throw new Error(`${file}: a WebP chunk ${chunk} this build doesn't size`);
}
md.core.ruler.push("figures", (state) => {
  const source = (state.env as { source?: string } | undefined)?.source;
  const t = state.tokens;
  for (let i = 0; i + 2 < t.length; i++) {
    if (t[i].type !== "paragraph_open" || t[i + 1].type !== "inline" || t[i + 2].type !== "paragraph_close") continue;
    const parts = (t[i + 1].children ?? []).filter((c) => !(c.type === "text" && c.content.trim() === ""));
    const linked = parts.length === 3 && parts[0].type === "link_open" && parts[1].type === "image" && parts[2].type === "link_close";
    const leads = linked ? String(parts[0].attrGet("href") ?? "") : "";
    const clip = leads.endsWith(".mp4");
    const live = linked && source ? /^site\/docs\/img\/how-it-works\/([\w-]+)-day\.webp$/.exec(posix.join(posix.dirname(source), String(parts[1].attrGet("src") ?? "")))?.[1] : undefined;
    if (!(clip || live || (parts.length === 1 && parts[0].type === "image"))) continue;
    const image = linked ? parts[1] : parts[0];
    const given = String(image.attrGet("src") ?? "");
    if (!source) throw new Error(`a figure, ${given}, outside a document of the repository's`);
    const file = posix.normalize(posix.join(posix.dirname(source), given));
    if (!file.startsWith("site/docs/img/")) throw new Error(`${source}: the figure ${given} isn't in site/docs/img/`);
    // The page is in docs/, and site/docs/img/ is copied to docs/img/.
    const src = posix.relative("site/docs", file);
    const night = src.replace(/-day\.webp$/, "-night.webp");
    const faced = file.endsWith("-day.webp") && existsSync(join(repo, file.replace(/-day\.webp$/, "-night.webp")));
    const { width, height } = webpSize(join(repo, file));
    const size = `width="${Math.round(width / FIGURE_SCALE)}" height="${Math.round(height / FIGURE_SCALE)}"`;
    const esc = md.utils.escapeHtml;
    const alt = esc(image.content);
    const one = (still: string, face: string) => {
      const cls = face ? ` class="face-${face}"` : "";
      if (!clip) return `<img${cls} src="${esc(still)}" alt="${alt}" ${size} loading="lazy">`;
      const movie = still.replace(/\.webp$/, ".mp4");
      return `<video${cls} controls muted loop playsinline preload="none" poster="${esc(still)}" ${size} aria-label="${alt}"><source src="${esc(movie)}" type="video/mp4"></video>`;
    };
    if (clip && leads !== given.replace(/\.webp$/, ".mp4")) throw new Error(`${source}: the clip ${leads} has another name than its poster ${given}`);
    const media = faced ? `${one(src, "day")}\n${one(night, "night")}` : one(src, "");
    const title = image.attrGet("title")?.toString();
    const shot = `<figure class="shot">\n${media}${title ? `\n<figcaption>${esc(title)}</figcaption>` : ""}\n</figure>\n`;
    let html = shot;
    if (live) {
      // On GitHub the still leads to the live figure, by the figure's own name: the headings and the
      // text around it can change.
      const at = `${ADDRESS}${DOCS.find((d) => d.source === source)?.href}#figure-${live}`;
      if (leads !== at) throw new Error(`${source}: the figure ${live} leads to ${leads}, not to ${at}`);
      html = `<div id="figure-${live}">\n${readFileSync(join(site, `how-it-works/${live}.html`), "utf8")}<noscript>${shot}</noscript>\n</div>\n`;
    }
    const block = new state.Token("html_block", "", 0);
    block.content = html;
    t.splice(i, 3, block);
  }
});

/** The longest word of inline code kept on one line (the site's design/README.md, "A doc page"). */
const WHOLE = 22;
// Inline code keeps each word, a run between spaces, whole where doc.css's .word holds it; a longer
// word, a path, still breaks anywhere, so it fits a phone.
md.renderer.rules.code_inline = (tokens, i, _options, _env, self) => {
  const word = (w: string) => (w && [...w].length <= WHOLE ? `<span class="word">${md.utils.escapeHtml(w)}</span>` : md.utils.escapeHtml(w));
  return `<code${self.renderAttrs(tokens[i])}>${tokens[i].content.split(" ").map(word).join(" ")}</code>`;
};

/** tickwave's group in the header: its main page under its name, then its other pages. */
const GROUP: { href: string; name: string; page: string; label?: string }[] = [
  { href: "index.html", name: "tickwave", page: "tickwave" },
  { href: "open.html", name: "Open", page: "tickwave/open" },
  // Docs shows as "Docs" and names the product to a screen reader (the site's design/README.md).
  { href: "docs/index.html", name: "Docs", page: "tickwave/docs", label: "tickwave docs" },
];

/** The section of a README under `heading`, its headings one level up: one source, no copy. */
function section(file: string, heading: string): string {
  const text = readFileSync(join(repo, file), "utf8");
  const from = text.indexOf(`\n## ${heading}\n`);
  if (from < 0) throw new Error(`${file} has no "${heading}" section`);
  const next = text.indexOf("\n## ", from + 1);
  return text.slice(from + 1, next < 0 ? undefined : next).replace(/^##(#*) /gm, "#$1 ");
}

/** Where tickwave's sources are published; a doc's source line links its file there. */
const REPOSITORY = "https://github.com/Escapement-Project/tickwave";

/** The project's address, where the shared header's places are. */
const PUBLISHED = "https://escapement-project.github.io";
/** The site's own address, where a doc's links write its pages and files (`pageLink`). */
const ADDRESS = `${PUBLISHED}/tickwave/`;

/** The version built, read as release.yml reads it: the release that publishes this site puts its
 * files in v<version>/. */
const VERSION = /^version = "(.*)"$/m.exec(readFileSync(join(repo, "crates/cli/Cargo.toml"), "utf8"))![1];
/** `markdown` with that version in the address of a release's files, which a doc writes with vX.Y.Z. */
const versioned = (markdown: string) => markdown.replaceAll(`${ADDRESS}vX.Y.Z/`, `${ADDRESS}v${VERSION}/`);

/** tickwave's docs in groups, as Verge's are: on the docs' index, in the rail and on the overview. */
const GROUPS: { id: string; title: string; about: string }[] = [
  { id: "using-it", title: "Using it", about: "Reading a recording in the browser or in the native viewer, converting a capture into one in the browser or on the command line, drawing a window of one as a figure, and reading one from Python." },
  { id: "in-your-page", title: "In your page", about: "The elements that put a capture in a page's text, and the charts that draw measurements." },
  { id: "the-files", title: "The files", about: "The recording format, and the sidecar of annotations that sits beside a recording." },
  { id: "for-authors", title: "For program and decoder authors", about: "How protocol decoding works and the rules a decoder keeps, what the commands' JSON says, and the Rust crate that draws recordings and their decoded tracks in an egui program." },
  { id: "building-it", title: "Building it yourself", about: "How tickwave's crates fit together, building tickwave from source, and running its checks." },
];

/** tickwave's docs, group by group, each with what it covers and its source. */
const DOCS: { href: string; group: string; name: string; markdown: string; description: string; source: string }[] = [
  {
    href: "docs/getting-started.html",
    group: "using-it",
    name: "Getting started",
    markdown: readFileSync(join(site, "docs/getting-started.md"), "utf8"),
    description: "Opening a capture of your own, reading its bus, leaving a note on it, and sending it to somebody or putting it in a page. Then the same from the command line.",
    source: "site/docs/getting-started.md",
  },
  {
    href: "docs/viewer.html",
    group: "using-it",
    name: "Viewer",
    markdown: readFileSync(join(site, "docs/viewer.md"), "utf8"),
    description: "Finding your way around a recording: moving, measuring, reading a bus and leaving notes. Then the keys, and what to do when a file won't open.",
    source: "site/docs/viewer.md",
  },
  {
    href: "docs/decoders.html",
    group: "using-it",
    name: "Decoders",
    markdown: readFileSync(join(site, "docs/decoders.md"), "utf8"),
    description: "Which buses tickwave reads, what to connect and set for each one, what its notes mean, and what to do when a decoder shows nothing.",
    source: "site/docs/decoders.md",
  },
  {
    href: "docs/native-viewer.html",
    group: "using-it",
    name: "Native viewer",
    markdown: readFileSync(join(site, "docs/native-viewer.md"), "utf8"),
    description: "tickwave-viewer, the desktop app: when it's worth having, getting it past macOS and Windows, where things are if you know the page, and what it does that the page doesn't.",
    source: "site/docs/native-viewer.md",
  },
  {
    href: "docs/converter.html",
    group: "using-it",
    name: "Converter",
    markdown: readFileSync(join(site, "docs/converter.md"), "utf8"),
    description: "Every command of tickwave: converting and merging captures, describing, opening and verifying recordings, checking and bundling sidecars, decoding, repairing and re-cutting.",
    source: "site/docs/converter.md",
  },
  {
    href: "docs/render.html",
    group: "using-it",
    name: "Render",
    markdown: readFileSync(join(site, "docs/render.md"), "utf8"),
    description: "A part of a recording as a picture, for a README, a paper or a slide: the command for each, choosing what it shows, and drawing them from a build script.",
    source: "site/docs/render.md",
  },
  {
    href: "docs/python.html",
    group: "using-it",
    name: "Python",
    markdown: readFileSync(join(site, "docs/python.md"), "utf8"),
    description: "A recording as numpy arrays: edges, samples, notes and decoded items by name, straight from a capture file or from Saleae's automation API.",
    source: "site/docs/python.md",
  },
  {
    href: "docs/worked-example.html",
    group: "using-it",
    name: "Worked example",
    markdown: readFileSync(join(site, "docs/worked-example.md"), "utf8"),
    description: "From a published recording to a page with a measurement in its text: finding it on the wire, reading its time, citing it, and checking that it's still there.",
    source: "site/docs/worked-example.md",
  },
  {
    href: "docs/elements.html",
    group: "in-your-page",
    name: "Elements",
    markdown: section("web/README.md", "The elements"),
    description: "Putting a recording in a page you're writing: a page to copy, what to do when nothing shows, and every attribute, style and event.",
    source: "web/README.md#the-elements",
  },
  {
    href: "docs/charts.html",
    group: "in-your-page",
    name: "Charts",
    markdown: readFileSync(join(repo, "CHARTS.md"), "utf8"),
    description: "tickwave's charts: measurements drawn against a setting, and their data.",
    source: "CHARTS.md",
  },
  {
    href: "docs/how-it-works.html",
    group: "the-files",
    name: "How it works",
    markdown: readFileSync(join(site, "docs/how-it-works.md"), "utf8"),
    description: "Why a recording stays quick to draw, to fetch and to decode, in figures you can take hold of: overview levels, byte ranges, stacked decoders and checkpoints.",
    source: "site/docs/how-it-works.md",
  },
  { href: "docs/format.html", group: "the-files", name: "Format", markdown: readFileSync(join(repo, "FORMAT.md"), "utf8"), description: "The recording format: times in whole ticks, the records a writer streams out, and the footer a reader reads first.", source: "FORMAT.md" },
  {
    href: "docs/decode-record.html",
    group: "the-files",
    name: "Decode record",
    markdown: readFileSync(join(repo, "DECODE-RECORD.md"), "utf8"),
    description: "What decoding a recording gave, kept in the file: its summaries, its density overview and its checkpoints.",
    source: "DECODE-RECORD.md",
  },
  {
    href: "docs/annotations.html",
    group: "the-files",
    name: "Sidecar",
    markdown: readFileSync(join(repo, "ANNOTATIONS.md"), "utf8"),
    description: "Annotations beside a recording: the hand-written file, a generator's, their fields and measures.",
    source: "ANNOTATIONS.md",
  },
  {
    href: "docs/decoding.html",
    group: "for-authors",
    name: "Writing a decoder",
    markdown: readFileSync(join(repo, "DECODING.md"), "utf8"),
    description: "How protocol decoding works: the host, a decoder's turns, what the host checks, checkpoints and windows, and writing a decoder.",
    source: "DECODING.md",
  },
  {
    href: "docs/answers.html",
    group: "for-authors",
    name: "JSON answers",
    markdown: readFileSync(join(repo, "ANSWERS.md"), "utf8"),
    description: "Every key that tickwave look, edges and measure write with --json: its type, what it says, and when it's null or missing.",
    source: "ANSWERS.md",
  },
  {
    href: "docs/egui.html",
    group: "for-authors",
    name: "egui crate",
    markdown: readFileSync(join(repo, "crates/egui/README.md"), "utf8"),
    description: "Drawing a recording, finished or being written, and its decoded tracks in an egui program.",
    source: "crates/egui/README.md",
  },
  {
    href: "docs/architecture.html",
    group: "building-it",
    name: "Architecture",
    markdown: readFileSync(join(repo, "ARCHITECTURE.md"), "utf8"),
    description: "tickwave's crates, what each owns and depends on, and how a recording reaches the screen.",
    source: "ARCHITECTURE.md",
  },
  {
    href: "docs/building.html",
    group: "building-it",
    name: "Building",
    markdown: section("README.md", "Building and testing"),
    description: "Building tickwave from source: the Rust crates, the browser's WebAssembly, the web build and the fuzz targets, and their checks.",
    source: "README.md#building-and-testing",
  },
];

/** The page each document published whole is at, by its file in the repository. */
const PAGE_OF = new Map(DOCS.filter((d) => !d.source.includes("#")).map((d) => [d.source, d.href]));

/** The ids of `markdown`'s headings, in order. */
const headingIds = (markdown: string, source: string) =>
  md.parse(markdown, { source }).filter((t) => t.type === "heading_open").map((t) => String(t.attrGet("id")));
const idsOf = new Map<string, string[]>();
/** The ids of the headings of the repository's Markdown file `file`. */
function idsIn(file: string): string[] {
  const ids = idsOf.get(file) ?? headingIds(readFileSync(join(repo, file), "utf8"), file);
  idsOf.set(file, ids);
  return ids;
}

/**
 * Where each heading of a section published alone is, by its file and its id there: the section's
 * own at its page (`README.md#building-and-testing`), one inside it at its place on that page.
 */
const SECTION_OF = new Map<string, string>(
  DOCS.filter((d) => d.source.includes("#")).flatMap((d) => {
    const [file, own] = d.source.split("#");
    const whole = idsIn(file);
    const from = whole.indexOf(own);
    if (from < 0) throw new Error(`${file} has no heading #${own}`);
    return headingIds(d.markdown, file).map((id, i) => [`${file}#${whole[from + i]}`, i === 0 ? d.href : `${d.href}#${id}`] as const);
  }),
);

/** The site's pages, whether or not they're written yet. */
const PAGES = new Set([...GROUP, ...DOCS].map((p) => p.href));

/**
 * A link of the document `source`, as its page in docs/ has it. A doc is written for GitHub, where
 * each link has to work too:
 * - another of the repository's documents by its file, relative to `source`: here the page it or its
 *   section is published as, or else the file on GitHub;
 * - a page or a file of the site by its published address: here relative, as every URL of the site's
 *   own is. A release's files, in v<version>/, keep their address, as the site is built without them.
 * A link to a file or a heading that isn't there stops the build.
 */
function pageLink(href: string, source: string): string {
  const dead = (why: string) => new Error(`${source}: the link ${href} ${why}`);
  if (href.startsWith(ADDRESS)) {
    const [, path, rest] = /^([^?#]*)(.*)$/s.exec(href.slice(ADDRESS.length))!;
    if (/^v\d+\.\d+\.\d+\//.test(path)) return href;
    const at = path.replace(/(^|\/)$/, "$1index.html");
    if (!PAGES.has(at) && !existsSync(join(out, at))) throw dead("names nothing the site has");
    return posix.relative("docs", at) + rest;
  }
  if (/^([a-z][a-z0-9+.-]*:|#|\/)/i.test(href)) return href;
  const [path, hash] = href.split(/#(.*)/s);
  const file = posix.normalize(posix.join(posix.dirname(source), path));
  if (file.startsWith("..") || !existsSync(join(repo, file))) throw dead("names no file in the repository");
  const fragment = hash === undefined ? "" : `#${hash}`;
  if (fragment && file.endsWith(".md") && !idsIn(file).includes(hash)) throw dead(`names no heading of ${file}`);
  const page = PAGE_OF.get(file);
  if (page) return posix.relative("docs", page) + fragment;
  const inSection = SECTION_OF.get(file + fragment);
  if (inSection) return posix.relative("docs", inSection);
  return `${REPOSITORY}/blob/HEAD/${file}${fragment}`;
}

const linkOpen = md.renderer.rules.link_open ?? ((tokens, i, options, _env, self) => self.renderToken(tokens, i, options));
md.renderer.rules.link_open = (tokens, i, options, env, self) => {
  const href = tokens[i].attrGet("href");
  const source = (env as { source?: string } | undefined)?.source;
  if (typeof href === "string" && source) tokens[i].attrSet("href", pageLink(href, source));
  return linkOpen(tokens, i, options, env, self);
};

/** A page's title: its name, tickwave's unless it is tickwave's main page, then the project's. */
const titled = (name: string | null) => [name, "tickwave", "Escapement Project"].filter(Boolean).join(" \u2013 ");

const layout = readFileSync(join(site, "layout.html"), "utf8");

/** A copy's text, after checking it still has the shape this build fills in. */
function shaped(name: string, markers: [string, number][]): string {
  const text = readFileSync(join(site, name), "utf8").trim();
  for (const [marker, count] of markers) {
    const n = text.split(marker).length - 1;
    if (count ? n !== count : n === 0) throw new Error(`site/${name}: expected ${count || "some"} ${marker}; the site's copy changed shape`);
  }
  return text;
}

// The shared header, with the project's mark and its places at the published site; the shared
// footer, with tickwave's licence.
const mark = readFileSync(join(site, "dial.svg"), "utf8").trim().replace("<svg ", '<svg aria-hidden="true" fill="currentColor" ');
// tickwave's mark, on the overview's plate, and its motion, which the shared mark.js plays.
const plateMark = readFileSync(join(site, "tickwave.svg"), "utf8").trim().replace("<svg ", '<svg width="66" height="66" aria-hidden="true" fill="currentColor" ');
const motion = `<script id="tickwave-mark" type="application/json">${readFileSync(join(site, "tickwave-mark.json"), "utf8").trim()}</script>`;
const TICKWAVE = '<a href="{{base}}/tickwave/" data-page="tickwave">tickwave</a>';
const shared = shaped("header.html", [["{{mark}}", 1], ["{{base}}", 0], [TICKWAVE, 1]]).replace("{{mark}}", () => mark);

/**
 * The header on the page at `path`: tickwave's link gives way to its group (the site's
 * design/README.md), each entry marked where the reader is. The page's own entry is "page"; the
 * entry it sits inside, as Docs is for a doc, and tickwave's name off its main page, are "true".
 */
function header(path: string, root: string): string {
  const within = (href: string) => href.endsWith("/index.html") && path.startsWith(href.slice(0, -"index.html".length));
  const group = GROUP.map(({ href, name, page, label }, i) => {
    const at = href === path ? "page" : i === 0 || within(href) ? "true" : null;
    return `<a href="${root}${href}" data-page="${page}"${label ? ` aria-label="${label}"` : ""}${at ? ` aria-current="${at}"` : ""}>${name}</a>`;
  }).join("");
  return shared.replace(TICKWAVE, () => `<span class="product">${group}</span>`).replaceAll("{{base}}", PUBLISHED);
}

const footer = shaped("footer.html", [["</div></footer>", 1]]).replace(
  "</div></footer>",
  "<span class=\"licence\">tickwave is free software under the MIT or Apache-2.0 licence.</span></div></footer>",
);
const esc = (s: string) => s.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);

/** Each page's published address, in the order written, for the sitemap. */
const addresses: string[] = [];

function page(path: string, opts: { title: string; description: string; kind: string; content: string }): void {
  const root = path.includes("/") ? "../" : "";
  // Where the page is published: a directory's index by the directory, as search shows it.
  const url = `${ADDRESS}${path.replace(/(^|\/)index\.html$/, "$1")}`;
  addresses.push(url);
  const html = layout.replace(/\{\{(\w+)\}\}/g, (_, key: string) => {
    switch (key) {
      case "title":
        return esc(opts.title);
      case "description":
        return esc(opts.description);
      // Where the page is published, which a link preview names and the canonical link gives.
      case "url":
        return esc(url);
      // The link preview's card, which the site's design/build.py draws.
      case "card":
        return esc(`${ADDRESS}card-tickwave.png`);
      case "root":
        return root;
      case "header":
        return header(path, root);
      case "footer":
        return footer;
      case "kind":
        return opts.kind;
      // The overview's head and sections set their own column, as the project's pages do, so its
      // sections' rules run the page's width.
      case "main":
        return opts.kind === "overview" ? "" : ' class="wrap"';
      case "content":
        return opts.content;
      default:
        throw new Error(`layout.html: no value for {{${key}}}`);
    }
  });
  writeFileSync(join(out, path), html);
}

/** The entities a hand-written page's code block may hold, and the characters they stand for. */
const ENTITIES: Record<string, string> = { "&lt;": "<", "&gt;": ">", "&quot;": '"', "&#39;": "'", "&amp;": "&" };

/** `html` with each `<pre><code class="language-…">` block highlighted as the docs' are. */
function highlightBlocks(html: string, name: string): string {
  return html.replace(/<pre><code class="language-(\w+)">([\s\S]*?)<\/code><\/pre>/g, (whole, lang: string, escaped: string) => {
    const code = escaped.replace(/&[#\w]+;/g, (e) => {
      const c = ENTITIES[e];
      if (c === undefined) throw new Error(`site/pages/${name}: a code block holds ${e}; add it to site.ts's entities`);
      return c;
    });
    const inner = highlight(code, lang);
    return inner ? `<pre><code class="language-${lang}">${inner}</code></pre>` : whole;
  });
}

// HTML pages say their description and kind in comments at the top, and may say their title. A
// page's title is otherwise its name in the header's group, and tickwave's main page is tickwave's.
// A code block marked with its language is highlighted.
for (const name of ["index.html", "open.html"]) {
  const text = readFileSync(join(site, "pages", name), "utf8");
  const meta = (key: string) => {
    const m = new RegExp(`<!-- ${key}: (.*?) -->`).exec(text);
    if (!m) throw new Error(`site/pages/${name}: no ${key}`);
    return m[1];
  };
  const title = /<!-- title: (.*?) -->/.exec(text)?.[1] ?? titled(name === GROUP[0].href ? null : GROUP.find((g) => g.href === name)!.name);
  // The published version's own address, which never changes, for a page to load tickwave from.
  const content = highlightBlocks(text.replaceAll("<!-- address -->", `https://escapement-project.github.io/tickwave/v${VERSION}/`), name)
    .replace(/^<!-- \w+: .*? -->\n/gm, "")
    .replace("<!-- mark -->", () => plateMark)
    .replace("<!-- motion -->", () => motion)
    .replace("<!-- docs -->", () => GROUPS.map((g) => `<div><dt><a href="docs/index.html#${g.id}">${g.title}</a></dt><dd>${esc(g.about)}</dd></div>`).join(""));
  page(name, { title, description: meta("description"), kind: meta("kind"), content });
}

/** A heading's text as the rail shows it: its HTML without the link to itself. */
const headingText = (inner: string) => inner.replace(/<a class="anchor"[^>]*>.*?<\/a>/g, "").trim();

/** The doc's sections and their subsections, from its rendered h2 and h3, as the rail's .toc. */
function contents(body: string): string {
  const sections: { id: string; text: string; subs: { id: string; text: string }[] }[] = [];
  for (const m of body.matchAll(/<h([23]) id="([^"]+)"[^>]*>([\s\S]*?)<\/h\1>/g)) {
    const entry = { id: m[2], text: headingText(m[3]) };
    if (m[1] === "2") sections.push({ ...entry, subs: [] });
    else sections.at(-1)?.subs.push(entry);
  }
  if (sections.length === 0) return "";
  const item = (e: { id: string; text: string }, inner = "") => `<li><a href="#${e.id}">${e.text}</a>${inner}</li>`;
  return `<ul class="toc">${sections.map((s) => item(s, s.subs.length ? `<ul>${s.subs.map((sub) => item(sub)).join("")}</ul>` : "")).join("")}</ul>`;
}

const squash = (parts: string[]) => parts.join("").replace(/\s+/g, " ").trim();

/**
 * A doc's sections for the docs' search, to the site's definition (design/README.md, "The search
 * index"): the text after the h1 and before the first h2 or h3 with an id, then each h2 or h3 with an
 * id and its text up to the next. A heading without an id, and h4 and deeper, stay in their section.
 * Text is plain, a heading's too, without the heading link, its whitespace collapsed and a space
 * between blocks. Read from the tokens the doc's article is rendered from, which hold no svg,
 * script, style or source line.
 */
function searchSections(tokens: Token[]): { id: string; heading: string | null; text: string }[] {
  const sections: { id: string; heading: string | null; parts: string[] }[] = [{ id: "", heading: null, parts: [] }];
  let into: "title" | "heading" | null = null;
  let heading: string[] = [];
  const put = (text: string) => (into ? heading : sections.at(-1)!.parts).push(text);
  for (const t of tokens) {
    const id = t.type === "heading_open" ? (t.attrGet("id")?.toString() ?? null) : null;
    if (t.type === "heading_open" && t.tag === "h1") {
      into = "title";
      heading = [];
    } else if (id && (t.tag === "h2" || t.tag === "h3")) {
      into = "heading";
      heading = [];
      sections.push({ id, heading: null, parts: [] });
    } else if (t.type === "heading_close" && into) {
      if (into === "heading") sections.at(-1)!.heading = squash(heading);
      into = null;
    } else if (t.type === "inline") {
      let link = false;
      for (const c of t.children ?? []) {
        if (c.type === "link_open" && c.attrGet("class") === "anchor") link = true;
        else if (link) link = c.type !== "link_close";
        else if (c.type === "text" || c.type === "code_inline") put(c.content);
        else if (c.type === "softbreak" || c.type === "hardbreak" || c.type === "image") put(" ");
      }
    } else if ((t.type === "fence" && t.info.trim() !== "mermaid") || t.type === "code_block") put(` ${t.content} `);
    // Every other token opens or closes a block: a space keeps the words either side of it apart.
    else put(" ");
  }
  return sections.map((s) => ({ id: s.id, heading: s.heading, text: squash(s.parts) })).filter((s) => s.id || s.text);
}

// The docs' search field, as the site's templates/partials/find.html has it, with tickwave's index
// and label; and the list its results go in.
const FIND = `<search class="find" data-index="search.json">
<input id="find" type="search" role="combobox" aria-label="Search tickwave's docs" aria-autocomplete="list" aria-expanded="false" aria-controls="found" placeholder="Search the docs" autocomplete="off" spellcheck="false" enterkeyhint="search">
<kbd class="key" aria-hidden="true">/</kbd>
<button class="clear" type="button" aria-label="Clear the search" hidden></button>
<p class="count" role="status"></p>
</search>`;
const FOUND = `<div class="found" id="found" role="listbox" aria-label="Sections found" hidden></div>`;

/**
 * A Markdown document as a docs page, in the project's doc frame (doc.css, doc.js and search.js, the
 * markup in the site's design/README.md): the search and every doc of tickwave's in a rail, this
 * one's sections under it, its source under its text, and on a narrow screen a bar that names the
 * section the reader is in. Returns its sections for the search.
 */
function doc(d: (typeof DOCS)[number]): { id: string; heading: string | null; text: string }[] {
  const title = /^# (.*)$/m.exec(d.markdown)?.[1].replace(/`/g, "") ?? d.name;
  const env = { source: d.source.split("#")[0] };
  const tokens = md.parse(versioned(d.markdown), env);
  const body = md.renderer.render(tokens, md.options, env);
  const docs = GROUPS.map((g) => {
    const items = DOCS.filter((o) => o.group === g.id).map(({ href, name }) => {
      const file = href.slice("docs/".length);
      return href === d.href ? `<li><a href="${file}" aria-current="page">${name}</a>${contents(body)}</li>` : `<li><a href="${file}">${name}</a></li>`;
    });
    return `<details class="group"${g.id === d.group ? " open" : ""}><summary>${g.title}</summary><ul>\n${items.join("\n")}\n</ul></details>`;
  }).join("\n");
  // The interactive figures' script and styles, on the page that has them.
  const figures = body.includes("data-figure=") ? '<link rel="stylesheet" href="../how-it-works.css">\n<script type="module" src="../how-it-works.js"></script>\n' : "";
  const content = `<div class="doc-wrap">
<button class="doc-bar" type="button" aria-expanded="false" aria-controls="doc-rail"><span class="label">Contents</span><span class="where">${esc(title)}</span></button>
<div class="doc-rail" id="doc-rail">
${FIND}
<div class="doc-list"><nav class="doc-nav" aria-label="tickwave's docs">
${docs}
</nav>
${FOUND}</div></div>
<article class="doc">${figures}${body}<p class="doc-source">From <a href="${REPOSITORY}/blob/HEAD/${d.source}">tickwave</a>, where changes to this page go.</p></article>
</div>`;
  page(d.href, { title: titled(d.name), description: d.description, kind: "doc-page", content });
  return searchSections(tokens);
}

// Each doc, and the search's index of their sections: the format and the definition of a section
// are the site's design/README.md's, "The search index".
const sections = DOCS.flatMap((d, n) => doc(d).map((s) => [n, s.id, s.heading ?? d.name, s.text]));
const docsIndex = DOCS.map((d) => [d.name, d.href.slice("docs/".length)]);
writeFileSync(join(out, "docs/search.json"), JSON.stringify({ docs: docsIndex, sections }));

// The docs' index, where the header's Docs leads: the search, and each doc with what it covers, in
// one list.
page("docs/index.html", {
  title: titled("Docs"),
  description: "tickwave's docs: getting started, its viewers and converter, figures with tickwave render, its elements and charts, the recording format and the sidecar, protocol decoding, the egui crate, its architecture, and building it.",
  kind: "docs-index-page",
  content: `<div class="docs-index">
<div class="docs-head">
<h1>tickwave's docs</h1>
${FIND}
</div>
<p class="intro">Each doc is written in <a href="${REPOSITORY}">tickwave's repository</a>.</p>
${FOUND}
<div class="doc-groups">
${GROUPS.map(
  (g) => `<div id="${g.id}"><h2 class="group">${g.title}</h2><ul>
${DOCS.filter((d) => d.group === g.id)
  .map(({ href, name, description }) => `<li><a href="${href.slice("docs/".length)}">${name}</a><p>${esc(description)}</p></li>`)
  .join("\n")}
</ul></div>`,
).join("\n")}
</div>
</div>`,
});

// The sitemap: every page, by the address its canonical link gives.
writeFileSync(
  join(out, "sitemap.xml"),
  `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${addresses.map((a) => `<url><loc>${esc(a)}</loc></url>`).join("\n")}
</urlset>
`,
);

console.log(`site: ${out}`);
