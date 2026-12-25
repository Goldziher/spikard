/**
 * Runs the criterion benches of the Node bridge inside this process.
 *
 * `mise run bench:binding:node` builds the addon and starts this script with `REPORT OUTPUT [--smoke]`.
 * REPORT receives the ids of the benches that ran, OUTPUT is criterion's directory.
 */

import { writeFileSync } from "node:fs";
import { addon, handler } from "./binding.mts";

const [report, output, ...flags] = process.argv.slice(2);
if (report === undefined || output === undefined) {
  throw new Error("usage: run-criterion.mts REPORT OUTPUT [--smoke]");
}

const finished = await addon.run(handler, output, flags.includes("--smoke"));
writeFileSync(report, JSON.stringify(finished));
// A handler registered with the addon keeps the event loop alive.
process.exit(0);
