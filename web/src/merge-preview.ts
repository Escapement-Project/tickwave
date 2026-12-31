// The merge's preview as a `src` the elements read: recordings already open, on one time axis.

import type { Annotation } from "./annotations.ts";
import { MergedSource } from "./merged-source.ts";
import { absolute, bundledIn, registerLoader, sourceFor, type BundledRead, type Loader } from "./registry.ts";
import { shownNames } from "./wasm/client.ts";

/** The notes that come along: in the recording at `src`, of the merge's channels, `loose` having by
 * input the ids of those on no channel. */
export interface PreviewNotes {
  readonly src: string;
  readonly loose: readonly (readonly string[])[];
}

interface Preview {
  readonly merged: MergedSource;
  readonly notes: Promise<PreviewNotes | null> | null;
}

const previews = new Map<string, Preview>();
let made = 0;
const loader: Loader = {
  accepts: (url) => previews.has(url.href),
  source: (url) => previews.get(url.href)!.merged,
  // All of them, since a view moves them: what it draws of a span may be of any other.
  async bundledIn(url) {
    const { merged, notes } = previews.get(url.href)!;
    const come = await notes;
    const read = come && (await bundledIn(absolute(come.src), null));
    return read && going(read, merged, come.loose);
  },
};

/** `read`, each note on no channel going by its recording's. */
function going(read: BundledRead, merged: MergedSource, loose: PreviewNotes["loose"]): BundledRead {
  const channels = loose.map((_, k) => merged.mergedInfo.channels.filter((_, i) => merged.origin(i).input === k).map((c) => c.name));
  const by = new Map(loose.flatMap((ids, k) => ids.map((id) => [id, channels[k]] as const)));
  const annotations = by.size === 0 ? read.annotations : read.annotations.map((a): Annotation => (by.has(a.id) ? { ...a, of: by.get(a.id) } : a));
  return { ...read, annotations };
}

/** Whether `url` is a merge's preview, which no file holds. */
export function isMergePreview(url: URL): boolean {
  return url.protocol === "tickwave-merge:";
}

/**
 * The recordings at `inputs`, each with its file's name without the extension, as one recording a
 * view draws: every channel of each, in order, a later input's clashing name taking its stem. It
 * draws at once, and `notes` as they come, null where nothing does.
 */
export async function previewMerge(inputs: readonly { readonly src: string; readonly stem: string }[], notes: Promise<PreviewNotes | null> | null = null): Promise<{ src: string; merged: MergedSource }> {
  const opened = await Promise.all(
    inputs.map(async ({ src, stem }) => {
      const source = await sourceFor(absolute(src));
      return { source, info: await source.info(), stem };
    }),
  );
  const merged = new MergedSource(opened, notes !== null);
  merged.shown = await shownNames(merged.mergedInfo.channels);
  if (made === 0) registerLoader(loader);
  const src = `tickwave-merge:${++made}`;
  previews.set(src, { merged, notes });
  return { src, merged };
}
