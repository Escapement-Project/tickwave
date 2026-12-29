// A made-up analog channel as Logic 2's binary export writes one, version 0.

/** `volts` sampled `rate` times a second from time 0. */
export function saleaeAnalog(rate: number, volts: Float32Array): Buffer {
  const head = Buffer.alloc(48);
  head.write("<SALEAE>", 0, "latin1");
  // The version, 0, is there already: the kind, analog; the start, 0; the rate; no downsampling;
  // how many samples.
  head.writeInt32LE(1, 12);
  head.writeBigUInt64LE(BigInt(rate), 24);
  head.writeBigUInt64LE(1n, 32);
  head.writeBigUInt64LE(BigInt(volts.length), 40);
  return Buffer.concat([head, Buffer.from(volts.buffer, volts.byteOffset, volts.byteLength)]);
}

/** Four currents, in amps, one too small for codes over the others' range: they are stored as floats. */
export const FOUR = [0, 2 ** -20, 1, 2.5];

/** `n` samples, a multiple of four: each four hold `FOUR`, in order at first and in an order of their
 * own from sample 100 on, so the samples take more room than a reader's first read of the file. */
export function fours(n: number): Float32Array {
  let at = 1;
  let turn = 0;
  return Float32Array.from({ length: n }, (_, i) => {
    if (i >= 100 && i % 4 === 0) {
      at = Math.imul(at, 1_103_515_245) + 12_345;
      turn = (at >>> 16) & 3;
    }
    return FOUR[(i % 4) ^ turn];
  });
}

/** 30 samples at 0 V and at 1 V each time, between them these many samples of a slope: up, down and
 * so on. The first is a rise that turns back at 0.6 V. */
const SLOPES = [40, 5, 10, 10, 20, 5];

/** A voltage whose slopes last a whole number of samples, and the sample each of them begins at. */
export function slopes(): { readonly volts: Float32Array; readonly starts: readonly number[] } {
  const volts = [...Array<number>(30).fill(0), 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.5, 0.4, 0.3, 0.2, 0.1, 0];
  const starts = SLOPES.map((samples, n) => {
    volts.push(...Array<number>(30).fill(n % 2));
    const start = volts.length - 1;
    for (let k = 1; k <= samples; k++) volts.push(n % 2 === 0 ? k / samples : 1 - k / samples);
    return start;
  });
  return { volts: Float32Array.from([...volts, ...Array<number>(60).fill(0)]), starts };
}
