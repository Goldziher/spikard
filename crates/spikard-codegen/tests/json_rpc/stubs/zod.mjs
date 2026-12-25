// What a generated JSON-RPC project uses of `zod`. A schema refuses only an object with the member `refused`.
const refusal = { success: false, error: { issues: [{ path: ["refused"], message: "refused by the stand-in" }] } };
const safeParse = (data) => (Object.hasOwn(data, "refused") ? refusal : { success: true, data });
const schema = new Proxy(function () {}, {
  get: (_target, name) => (name === "safeParse" ? safeParse : schema),
  apply: () => schema,
});

export const z = schema;
