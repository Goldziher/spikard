import { expect, test } from "vitest";
import { start } from "../support.ts";

async function post(body: string): Promise<Response> {
  const url = await start(import.meta.dirname);
  return fetch(`${url}/orders`, { method: "POST", headers: { "content-type": "application/json" }, body });
}

test("a valid order reaches the handler", async () => {
  const response = await post(JSON.stringify({ item: "tea", quantity: 2 }));

  expect(response.status).toBe(201);
  expect(await response.json()).toEqual({ item: "tea", total: 6 });
});

test("a limit of the document is checked", async () => {
  const response = await post(JSON.stringify({ item: "tea", quantity: 0 }));

  expect(response.status).toBe(422);
  expect(await response.json()).toMatchObject({
    title: "Request Validation Failed",
    errors: [{ loc: ["body", "quantity"], type: "greater_than_equal" }],
  });
});

test("malformed JSON is a bad request", async () => {
  const response = await post('{"item":');

  expect(response.status).toBe(400);
  expect(await response.json()).toMatchObject({ detail: "Invalid JSON in request body" });
});
