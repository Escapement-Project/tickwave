import type { Annotation, Sidecar } from "./annotations.ts";
import { absolute, annotationsFromText, bundledHandFor, infoFor } from "./registry.ts";
import type { RecordingInfo } from "./source.ts";

/** What a recording is, from its head: what the viewer lists beside a view. Shared with every element. */
export function recordingInfo(src: string): Promise<RecordingInfo> {
  return infoFor(absolute(src));
}

/**
 * The annotations of a sidecar whose hand-written file is `text`, checked against the recording at
 * `src` as `tickwave annotations check` checks them. Its includes are read beside `annotations`,
 * the sidecar's address; when that is null, from the files registered with the recording, else
 * from the files the recording bundles. Rejects with every problem, one a line.
 */
export async function resolveSidecar(src: string, text: string, annotations: string | null): Promise<Annotation[]> {
  return (await readSidecar(src, text, annotations)).annotations;
}

/** As `resolveSidecar`, with the roles and the stored view the sidecar declares. */
export async function readSidecar(src: string, text: string, annotations: string | null): Promise<Sidecar> {
  const read = await annotationsFromText(text, annotations ? absolute(annotations) : null, absolute(src));
  if (read.problems?.length) throw new Error(read.problems.join("\n"));
  return read;
}

/**
 * The hand-written file of the sidecar bundled into the recording at `src`, its name and text, or
 * null where the recording bundles none: what a page that edits the recording's sidecar starts
 * from. Handed back as text with no address, to `readSidecar` or a view's `annotationsText`, its
 * includes are read from the same bundle.
 */
export function bundledSidecar(src: string): Promise<{ name: string; text: string } | null> {
  return bundledHandFor(absolute(src));
}
