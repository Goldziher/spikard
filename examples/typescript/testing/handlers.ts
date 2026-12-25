/** The handlers, in a module that a test can import without starting the server. */

// region: handlers
import { z } from "zod";

export const Numbers = z.object({ numbers: z.array(z.number()) });

export async function add(request: { body: z.infer<typeof Numbers> }) {
  return { content: { sum: request.body.numbers.reduce((sum, value) => sum + value, 0) } };
}
// endregion
