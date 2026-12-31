// tickwave's own WASM modules, each fetched and compiled once.

import { spoken, tr } from "./tr.ts";

/** How often a part of tickwave is asked for before it is said not to load, and how long after one
 * try the next is, ms. */
export const TRIES = 3;
export const AFTER_MS = 1000;

/** Of an answer that another try won't change. */
class Refused extends Error {}

async function compiled(url: URL, cache?: RequestCache): Promise<WebAssembly.Module> {
  const res = await fetch(url, { cache });
  const why = `${tr("a part of tickwave didn't load")}: ${url.href}: HTTP ${res.status}`;
  if (!res.ok) throw res.status < 500 ? new Refused(why) : new Error(why);
  const typed = res.headers.get("content-type")?.split(";")[0].trim() === "application/wasm";
  return typed ? WebAssembly.compileStreaming(res) : WebAssembly.compile(await res.arrayBuffer());
}

async function tried(url: URL): Promise<WebAssembly.Module> {
  for (let left = TRIES - 1; ; left--) {
    try {
      return await compiled(url, left < TRIES - 1 ? "reload" : undefined);
    } catch (e) {
      if (left === 0 || e instanceof Refused) throw e;
    }
    await new Promise((resolve) => setTimeout(resolve, AFTER_MS));
  }
}

/** What gives the module at `url`, which it compiles as it comes where the server gives it its type.
 * One that didn't load is asked for afresh the next time. */
export function moduleAt(url: URL): () => Promise<WebAssembly.Module> {
  let got: Promise<WebAssembly.Module> | null = null;
  return () =>
    (got ??= tried(url).catch((e: unknown) => {
      got = null;
      throw e;
    }));
}

/** What loads the module at `url` by its own `init`, and has it `speak` as the page does. */
export function loaderOf(url: URL, init: (from: { module_or_path: WebAssembly.Module }) => Promise<unknown>, speak: (json: string) => void): () => Promise<void> {
  const module = moduleAt(url);
  // Told again, the module would keep a second copy of the language.
  let told = false;
  return async () => {
    await init({ module_or_path: await module() });
    if (!told) tell(speak);
    told = true;
  };
}

/** Has a module `speak` as the page does, or English where there is something wrong with the language: a
 * recording opens all the same. */
export function tell(speak: (json: string) => void): void {
  const language = spoken();
  try {
    if (language) speak(JSON.stringify(language));
  } catch (e) {
    console.error(`tickwave: the page's language doesn't read: ${e instanceof Error ? e.message : e}`);
  }
}
