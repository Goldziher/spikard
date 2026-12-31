```typescript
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
```
