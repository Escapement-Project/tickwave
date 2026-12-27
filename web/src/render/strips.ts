// Shapes in bands, drawn by the column. A view zoomed out has thousands of shapes in a band, a few
// columns wide or less: a rectangle each costs a browser far more than the columns they cover do.
// So a band's shapes are a row of an image, a pixel a device-pixel column, drawn stretched to the
// band's height.

let sheet: CanvasRenderingContext2D | null = null;

/** `colour` ([red, green, blue, alpha], as `rgba` gives it) as an image's pixel, its alpha left 0. */
export const inkOf = ([r, g, b]: readonly [number, number, number, number]): number => r | (g << 8) | (b << 16);

/** Draws rows of an image of `pixels`, `columns` a row, from device-pixel column `left` on: each of
 * `at` a row, and the device-pixel rows it is stretched over. */
export function drawSheet(ctx: CanvasRenderingContext2D, pixels: Uint32Array<ArrayBuffer>, columns: number, left: number, at: readonly (readonly [row: number, y: number, height: number])[]): void {
  const image = new ImageData(new Uint8ClampedArray(pixels.buffer), columns);
  sheet ??= document.createElement("canvas").getContext("2d")!;
  const { canvas } = sheet;
  if (canvas.width < columns) canvas.width = columns;
  if (canvas.height < image.height) canvas.height = image.height;
  sheet.putImageData(image, 0, 0);
  ctx.save();
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.imageSmoothingEnabled = false;
  for (const [row, y, height] of at) if (height > 0) ctx.drawImage(canvas, 0, row, columns, 1, left, y, columns, height);
  ctx.restore();
}
