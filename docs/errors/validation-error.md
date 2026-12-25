<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Request Validation Failed

The request is well formed but does not match its schema; `errors` lists each failure.

| Member | Value |
| --- | --- |
| `code` | `validation_error` |
| `status` | `422` |
| `type` | `https://goldziher.github.io/spikard/errors/validation-error` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/validation-error",
  "title": "Request Validation Failed",
  "status": 422,
  "detail": "1 validation error in request",
  "code": "validation_error",
  "errors": [
    {
      "type": "missing",
      "loc": [
        "body",
        "name"
      ],
      "msg": "Field required"
    }
  ]
}
```

## What to do

Correct every entry of `errors`: `loc` is the path to the rejected value, starting with the part of the request, `type` is the rule that failed, and `ctx` holds the limits of the rule.

[All problem codes](../errors.md)
