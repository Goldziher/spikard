import { expect, test } from "vitest";
import { start } from "../support.ts";

test("greets the name in the path", async () => {
  const url = await start(import.meta.dirname);

  const response = await fetch(`${url}/hello/Ada`);

  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({ message: "Hello, Ada!" });
});

test("answers an unknown path with 404", async () => {
  const url = await start(import.meta.dirname);

  const response = await fetch(`${url}/goodbye`);

  expect(response.status).toBe(404);
  expect(await response.text()).not.toContain("Hello");
});
