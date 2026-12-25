/**
 * Times the Node handler bridge from JavaScript, next to the same handler in Rust.
 *
 * Run it with `mise run bench:binding:node`, which builds the addon. `prepare` checks what both handlers
 * answer, so only a correct bridge is timed.
 */

import { describe, test } from "vitest";
import { addon, handler } from "./binding.mts";

const TIMEOUT_MS = 60_000;
const once = { iterations: 1, time: 0, warmup: false };
const options = process.env["SPIKARD_BENCH_SMOKE"] === undefined ? {} : once;

describe("conversion", () => {
  test.for(addon.cases())("%s", { timeout: TIMEOUT_MS }, async (name, { bench }) => {
    const conversion = await addon.prepare(name, handler);
    await bench.compare(
      bench("direct", () => conversion.direct()),
      bench("bridge", () => conversion.bridge()),
      options,
    );
  });
});
