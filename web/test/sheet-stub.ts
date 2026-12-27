// Stand-ins, in node, for the canvases the renderer makes: the one it reads a colour back from
// (palette.ts's `rgba`), and the one it draws strips from (strips.ts).

/** A row of an image as a context drew it: its columns' pixels, red first, from device-pixel column
 * `x` on, over the device-pixel rows from `y`. */
export interface Strip {
  readonly pixels: readonly (readonly [r: number, g: number, b: number, a: number])[];
  readonly x: number;
  readonly y: number;
  readonly height: number;
}

interface Image {
  readonly data: Uint8ClampedArray;
  readonly width: number;
}

/** The strip that `drawImage`'s arguments draw. */
export function stripOf([canvas, , row, columns, , x, y, , height]: readonly unknown[]): Strip {
  const { data, width } = (canvas as { image: Image }).image;
  const at = 4 * width * Number(row);
  const pixels = Array.from({ length: Number(columns) }, (_, c) => Array.from(data.subarray(at + 4 * c, at + 4 * c + 4)) as [number, number, number, number]);
  return { pixels, x: Number(x), y: Number(y), height: Number(height) };
}

/** The picture `strips` draw on white over `height` device-pixel rows, each over those before it: a
 * line a row, as its runs of a colour, "from to: red green blue", white left out. */
export function painted(strips: readonly Strip[], height: number): string[] {
  const rows = Array.from({ length: height }, () => new Map<number, readonly number[]>());
  for (const { pixels, x, y, height: h } of strips) {
    for (const row of rows.slice(y, y + h)) {
      pixels.forEach(([r, g, b, a], c) => {
        const under = row.get(x + c) ?? [255, 255, 255];
        if (a > 0) row.set(x + c, [r, g, b].map((v, k) => (v * a + under[k] * (255 - a)) / 255));
      });
    }
  }
  return rows.map((row) => {
    const runs: { from: number; to: number; colour: string }[] = [];
    for (const [c, p] of [...row].sort(([a], [b]) => a - b)) {
      const [last, colour] = [runs.at(-1), p.map(Math.round).join(" ")];
      if (last?.to === c && last.colour === colour) last.to++;
      else runs.push({ from: c, to: c + 1, colour });
    }
    return runs.map((r) => `${r.from} ${r.to}: ${r.colour}`).join(", ");
  });
}

/** Puts them in place for the test `t`. A colour reads back where it is written `#rgb` or
 * `#rrggbb`. */
export function canvases(t: { after: (f: () => void) => void }): void {
  const g = globalThis as { document?: unknown; ImageData?: unknown };
  const before = { document: g.document, ImageData: g.ImageData };
  g.ImageData = function (data: Uint8ClampedArray, width: number) {
    return { data, width, height: data.length / 4 / width };
  };
  g.document = {
    createElement: () => {
      const canvas: { width: number; height: number; image?: Image; getContext?: () => unknown } = { width: 300, height: 150 };
      const ctx = {
        canvas,
        fillStyle: "",
        clearRect() {},
        fillRect() {},
        getImageData: () => {
          const hex = ctx.fillStyle.slice(1);
          return { data: [...(hex.length === 3 ? [...hex].map((h) => h + h) : hex.match(/../g)!).map((h) => parseInt(h, 16)), 255] };
        },
        putImageData: (image: Image) => (canvas.image = image),
      };
      canvas.getContext = () => ctx;
      return canvas;
    },
  };
  t.after(() => Object.assign(g, before));
}
