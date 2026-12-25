import { expect, test } from "vitest";
import { start } from "../support.ts";

test("a known order is returned", async () => {
  const url = await start(import.meta.dirname);

  const response = await fetch(`${url}/orders/1`);

  expect(response.status).toBe(200);
  expect(await response.json()).toEqual({ status: "open" });
});

test("an unknown order is a not found problem", async () => {
  const url = await start(import.meta.dirname);

  const response = await fetch(`${url}/orders/9`);

  expect(response.status).toBe(404);
  expect(response.headers.get("content-type")).toBe("application/problem+json");
  expect(await response.json()).toEqual({
    type: "https://example.com/problems/no-order",
    title: "Order Not Found",
    status: 404,
    detail: "There is no such order",
  });
});

test("cancelling a shipped order is a conflict", async () => {
  const url = await start(import.meta.dirname);

  const conflict = await fetch(`${url}/orders/2`, { method: "DELETE" });
  expect(conflict.status).toBe(409);
  expect(conflict.headers.get("content-type")).toBe("application/problem+json");
  expect(await conflict.json()).toEqual({
    type: "https://example.com/problems/order-shipped",
    title: "Order Already Shipped",
    status: 409,
    detail: "A shipped order cannot be cancelled",
  });

  const cancelled = await fetch(`${url}/orders/1`, { method: "DELETE" });
  expect(cancelled.status).toBe(200);
  expect(await cancelled.json()).toEqual({ status: "cancelled" });
});
