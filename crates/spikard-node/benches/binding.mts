/** What the Node conversion benches share: the addon under test and the handler they call through it. */

import { createRequire } from "node:module";

interface HandlerRequest {
  readonly body: unknown;
  readonly raw_body: ArrayLike<number>;
}

interface HandlerResponse {
  readonly content: unknown;
  readonly status_code: number;
  readonly headers: Readonly<Record<string, string>>;
}

/** The addon calls a handler the way the binding does, with an error first. */
type Handler = (error: Error | null, request: HandlerRequest) => HandlerResponse;

interface Conversion {
  bridge(): Promise<void>;
  direct(): Promise<void>;
}

interface Addon {
  cases(): string[];
  prepare(name: string, handler: Handler): Promise<Conversion>;
  run(handler: Handler, output: string, smoke: boolean): Promise<string[]>;
}

const path = process.env["SPIKARD_BENCH_ADDON"];
if (path === undefined) {
  throw new Error("SPIKARD_BENCH_ADDON is not set; run `mise run bench:binding:node`");
}

export const addon = createRequire(import.meta.url)(path) as Addon;

/** Returns the parsed body, and the length of the raw body in a header. */
export const handler: Handler = (error, request) => {
  if (error !== null) {
    throw error;
  }
  return {
    content: request.body,
    status_code: 200,
    headers: { "x-body-length": String(request.raw_body.length) },
  };
};
