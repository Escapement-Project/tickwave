// Decodes a recording through the WASM build and prints each digital channel's edge count, tick
// sum and XOR, for comparison against values computed independently from the source. Where a
// channel's finest level is in overview blocks, it also checks that level against the channel's
// items: a digital channel's densities against its edges, an analog channel's minimums and
// maximums against its samples' values.
//   node crates/wasm/check.mjs FILE.tickwave
import { readFileSync } from "node:fs";
import { ask, open } from "./whole.mjs";

const file = readFileSync(process.argv[2]);
const rec = open(file);
const header = JSON.parse(rec.header);
/// Items a read takes at most, about, so a long recording's are never all held.
const AT_ONCE = 2 ** 20;
let ok = true;

/// Ticks [start, end) in spans that hold about `AT_ONCE` items or fewer, as `count` gives them.
function* spans(count, start, end) {
  if (end - start < 2 || count(start, end) <= AT_ONCE) return yield [start, end];
  const mid = start + Math.floor((end - start) / 2);
  yield* spans(count, start, mid);
  yield* spans(count, mid, end);
}

header.channels.forEach((c, k) => {
  // The finest level, where it is in overview blocks rather than the strip.
  const finest = c.overview_blocks?.[0]?.shift ?? null;
  const buckets = finest === null ? 0 : Math.ceil(header.length / 2 ** finest);
  const sums = { count: 0, sum: 0n, xor: 0n, buckets: new Set() };
  let extremes = null;
  if (finest !== null && c.kind === "analog") {
    if (c.break_count) throw new Error(`${c.name}: its breaks are in list pages, which this doesn't read`);
    const [num, den] = c.period;
    const runs = [[0, c.first], ...(c.breaks ?? []).map(([index, tick]) => [index, tick])];
    if (c.count * num >= 2 ** 53) throw new Error(`${c.name}: sample ticks pass 2^53`);
    // An f32 or codes channel's values come as f32; f64 and int channels' as f64.
    const Floats = c.coding.type === "f64" || c.coding.type === "int" ? Float64Array : Float32Array;
    extremes = {
      // Sample i of the run that starts at [index, tick] sits at tick + floor((i - index) x period).
      tick: (i) => {
        let r = runs.length - 1;
        while (runs[r][0] > i) r--;
        return runs[r][1] + Math.floor(((i - runs[r][0]) * num) / den);
      },
      min: new Floats(buckets).fill(Infinity),
      max: new Floats(buckets).fill(-Infinity),
      checked: 0,
    };
  }
  if (c.kind === "digital") {
    for (const [s, e] of spans((s, e) => ask(rec, file, () => rec.edgeCount(k, s, e)), 0, header.length)) {
      for (const t of ask(rec, file, () => rec.edges(k, s, e)).ticks) {
        sums.count++;
        sums.sum += BigInt(t);
        sums.xor ^= BigInt(t);
        if (finest !== null) sums.buckets.add(Math.floor(t / 2 ** finest));
      }
    }
    console.log(c.name, sums.count, sums.sum, sums.xor);
  } else if (extremes) {
    let read = 0;
    for (const [s, e] of spans((s, e) => ((e - s) * c.period[1]) / c.period[0], 0, header.length)) {
      const { first, values } = ask(rec, file, () => rec.samples(k, s, e));
      values.forEach((v, j) => {
        if (Number.isNaN(v)) return;
        const b = Math.floor(extremes.tick(first + j) / 2 ** finest);
        if (v < extremes.min[b]) extremes.min[b] = v;
        if (v > extremes.max[b]) extremes.max[b] = v;
      });
      read += values.length;
    }
    if (read !== c.count) throw new Error(`${c.name}: ${read} samples of ${c.count}`);
  }
  if (finest === null) return;
  let changed = 0;
  for (let b = 0; b < buckets; b += AT_ONCE) {
    const level = ask(rec, file, () => rec.overview(k, b * 2 ** finest, (b + AT_ONCE) * 2 ** finest, 2 ** finest));
    if (level.bucket !== 2 ** finest || level.start !== b * 2 ** finest) throw new Error(`${c.name}: a level of ${level.bucket} from ${level.start}`);
    if (extremes) {
      // A page reads none of a channel's buckets past its last sample: no sample lies there either.
      const n = Math.min(AT_ONCE, buckets - b);
      for (let i = 0; i < n; i++) {
        const [min, max] = i < level.min.length ? [level.min[i], level.max[i]] : [Infinity, -Infinity];
        if (min !== extremes.min[b + i] || max !== extremes.max[b + i]) {
          console.log(`${c.name}: bucket ${b + i} holds ${min}..${max}, the samples ${extremes.min[b + i]}..${extremes.max[b + i]}`);
          process.exit(1);
        }
      }
      extremes.checked += n;
    } else for (const d of level.density) if (d > 0) changed++;
  }
  if (extremes) {
    console.log(`${c.name}: 2^${finest} minimums and maximums match the samples in ${extremes.checked} of ${buckets} buckets`);
    ok &&= extremes.checked === buckets;
  }
  if (c.kind === "digital") {
    console.log(`${c.name}: 2^${finest} buckets with an edge: ${changed}, from edges: ${sums.buckets.size}`);
    ok &&= changed === sums.buckets.size;
  }
});
if (!ok) process.exit(1);
