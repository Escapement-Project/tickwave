// The files a reader hands the page: from a file field, a folder's, or a drop.

/** Hands `go` what `field` was given, and empties it: the same files again are a change too. */
export function chosen(field: HTMLInputElement, go: (files: File[]) => void): void {
  field.addEventListener("change", () => {
    const files = [...(field.files ?? [])];
    field.value = "";
    go(files);
  });
}

/** Of a chosen folder's `list`, its own files and its name: an export keeps none in folders of
 * its own. */
export function inFolder(list: readonly File[]): [File[], string | null] {
  const own = list.filter((f) => f.webkitRelativePath.split("/").length === 2);
  return [own, own[0]?.webkitRelativePath.split("/")[0] ?? null];
}

/** The files of a dropped folder, read from its entries; or the dropped files themselves. */
export async function dropped(data: DataTransfer): Promise<{ files: File[]; folder: string | null }> {
  const entries = [...data.items].map((i) => i.webkitGetAsEntry()).filter((e): e is FileSystemEntry => e !== null);
  const dir = entries.length === 1 && entries[0].isDirectory ? (entries[0] as FileSystemDirectoryEntry) : null;
  if (!dir) return { files: [...data.files], folder: null };
  const reader = dir.createReader();
  const all: FileSystemEntry[] = [];
  for (;;) {
    const batch = await new Promise<FileSystemEntry[]>((resolve, reject) => reader.readEntries(resolve, reject));
    if (batch.length === 0) break;
    all.push(...batch);
  }
  const files = await Promise.all(
    all.filter((e) => e.isFile).map((e) => new Promise<File>((resolve, reject) => (e as FileSystemFileEntry).file(resolve, reject))),
  );
  return { files, folder: dir.name };
}
