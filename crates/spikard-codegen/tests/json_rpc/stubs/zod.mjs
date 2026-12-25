// What a generated JSON-RPC project uses of `zod`. Every schema accepts everything.
const schema = new Proxy(function () {}, {
  get: (_target, name) => (name === "safeParse" ? (data) => ({ success: true, data }) : schema),
  apply: () => schema,
});

export const z = schema;
