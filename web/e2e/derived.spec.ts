// A note on a derived channel (ANNOTATIONS.md, "Fields"), on fixtures/energy.tickwave, whose P is
// computed from I and V.

import { test, expect } from "@playwright/test";
import { noted } from "./shelf.ts";

const SIDECAR = `format = "tickwave-annotations/1"
recording_id = "blake3:d9a38a24d16a4cdb984ed2a901f89973b02a8c44d80cf3a5deed33b489148326"

[[role]]
name = "peak"
colour = "#ff0000"

[[annotation]]
id = "on-p"
start = "1 ms"
end = "20 ms"
channels = ["P"]
label = "On P"
kind = "note"
paint = "peak"

[[annotation]]
id = "on-v"
start = "2 ms"
end = "3 ms"
channels = ["V"]
label = "On V"
kind = "note"
`;

test("a note on a derived channel shows where that channel does, and paints its row", async ({ page }) => {
  await page.route("**/fixtures/energy.annotations.toml", (route) => route.fulfill({ status: 200, contentType: "text/plain", body: SIDECAR }));
  const warned: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "warning" || m.type() === "error") warned.push(m.text());
  });
  for (const [channels, red] of [["P", true], ["V", false], ["V P", true]] as const) {
    await page.goto(`/e2e/pages/view.html?open&editor&src=fixtures/energy.tickwave&annotations=fixtures/energy.annotations.toml&channels=${encodeURIComponent(channels)}`);
    const view = page.locator("#v");
    await view.evaluate((v) => (v as unknown as { settled(): Promise<void> }).settled());
    await expect(noted(view), channels).toHaveText("2");
    await expect(view.locator(".notice"), channels).toBeHidden();
    const painted = await view.evaluate((v) => {
      const canvas = v.shadowRoot!.querySelector<HTMLCanvasElement>(".drawing")!;
      const { data } = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height);
      let n = 0;
      for (let k = 0; k < data.length; k += 4) if (data[k] > 250 && data[k + 1] < 5 && data[k + 2] < 5 && data[k + 3] > 250) n++;
      return n;
    });
    expect(painted > 50, `${channels}: ${painted} red pixels`).toBe(red);
  }
  expect(warned).toEqual([]);
});
