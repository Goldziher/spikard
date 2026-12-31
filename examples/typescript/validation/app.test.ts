import { expect, test } from "vitest";
import { start } from "../support.ts";

// region: problem-codes
import { ProblemCode } from "@spikard/node";

/** Say what a client does about the `code` member of a problem document. */
function nextStep(code: ProblemCode): string {
  switch (code) {
    case ProblemCode.ValidationError:
      return "correct the listed fields";
    case ProblemCode.RateLimited:
      return "wait, then send the request again";
    default:
      return "report the failure";
  }
}
// endregion

async function post(body: string): Promise<Response> {
  const url = await start(import.meta.dirname);
  return fetch(`${url}/orders`, { method: "POST", headers: { "content-type": "application/json" }, body });
}

test("a valid order reaches the handler", async () => {
  const response = await post(JSON.stringify({ item: "tea", quantity: 2 }));

  expect(response.status).toBe(201);
  expect(await response.json()).toEqual({ item: "tea", quantity: 2 });
});

test("every invalid field is reported", async () => {
  const response = await post(JSON.stringify({ item: "", quantity: 0 }));

  expect(response.status).toBe(422);
  const problem = (await response.json()) as { code: ProblemCode };
  expect(nextStep(problem.code)).toBe("correct the listed fields");
  expect(problem).toMatchObject({
    title: "Request Validation Failed",
    detail: "2 validation errors in request",
    errors: expect.arrayContaining([
      expect.objectContaining({ loc: ["body", "item"], type: "string_too_short" }),
      expect.objectContaining({ loc: ["body", "quantity"], type: "greater_than_equal" }),
    ]),
  });
});

test("malformed JSON is a bad request", async () => {
  const response = await post('{"item":');

  expect(response.status).toBe(400);
  expect(await response.json()).toMatchObject({ detail: "Invalid JSON in request body" });
});
