// The "How it works" page's figures, each started as the reader comes to it.

import { drawing } from "./drawing.ts";
import { fetching } from "./fetching.ts";
import type { Checkpoints, Passage } from "./decoded.ts";
import { jump } from "./jump.ts";
import { stack } from "./stack.ts";
import { inflated, Recording } from "./trace.ts";
import { rulesFrom, rulesReady, useRules } from "../../web/src/rules.ts";
import { compiled } from "../../web/src/wasm/instances.ts";

const here = new URL(".", import.meta.url);
rulesFrom(() => void compiled(new URL("tickwave.wasm", here)).then(useRules));
let recording: Promise<Recording> | null = null;
const oscan1 = () => (recording ??= inflated(new URL("how-it-works/oscan1.bin.gz", here)).then((b) => new Recording(b)));
const json = async (name: string): Promise<unknown> => JSON.parse(new TextDecoder().decode(await inflated(new URL(`how-it-works/${name}.json.gz`, here))));

const FIGURES: Record<string, (root: HTMLElement) => Promise<void>> = {
  fetching: async (root) => fetching(root, await oscan1()),
  stack: async (root) => stack(root, (await json("stack")) as Passage),
  jump: async (root) => jump(root, (await json("jump")) as Checkpoints),
  drawing: async (root) => drawing(root, (await oscan1()).spotted),
};

const coming = new IntersectionObserver((seen) => {
  for (const { isIntersecting, target } of seen) {
    if (!isIntersecting) continue;
    coming.unobserve(target);
    const root = target as HTMLElement;
    rulesReady().then(() => FIGURES[root.dataset.figure!](root)).then(
      () => root.setAttribute("data-ready", ""),
      (e: unknown) => {
        console.error(e);
        // The still that stands in where no script runs.
        const still = root.nextElementSibling;
        if (still?.localName === "noscript") root.outerHTML = still.textContent;
      },
    );
  }
}, { rootMargin: "600px" });
for (const root of document.querySelectorAll<HTMLElement>("[data-figure]")) if (root.dataset.figure! in FIGURES) coming.observe(root);
