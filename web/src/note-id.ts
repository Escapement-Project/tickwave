/** The words of `text` in lower case, of letters and digits that every file and address takes. */
export function words(text: string): string[] {
  return text.toLowerCase().normalize("NFKD").replace(/[\u0300-\u036f]/g, "").match(/[a-z0-9]+/g) ?? [];
}

/** An id made from a note's label, unlike every id in `taken`. */
export function idFrom(label: string, taken: ReadonlySet<string>): string {
  const base = words(label).join("-").slice(0, 40).replace(/-+$/, "") || "annotation";
  if (!taken.has(base)) return base;
  for (let n = 2; ; n++) if (!taken.has(`${base}-${n}`)) return `${base}-${n}`;
}
