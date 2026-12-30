/** `App.config` refuses a key that the server configuration does not have. Needs the compiled binding. */

import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { test } from "vitest";

const { App } = createRequire(import.meta.url)("..");

test("an unknown key in the server configuration throws before the server listens", () => {
  for (const [config, name] of [
    [{ maxBodySiz: 1024 }, "max_body_siz"],
    [{ compression: { gzipp: true } }, "gzipp"],
  ]) {
    assert.throws(() => new App().config(config), {
      name: "TypeError",
      message: new RegExp(`invalid server configuration: .*unknown field \`${name}\``),
    });
  }
});

test("the keys of the AsyncAPI document are not checked", () => {
  new App().config({ asyncapi: { enabled: true, spec: { defaultContentType: "application/json" } } });
});
