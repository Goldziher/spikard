<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Configuration Error

The server configuration does not allow the request to be processed.

| Member | Value |
| --- | --- |
| `code` | `configuration_error` |
| `status` | `500` |
| `type` | `https://goldziher.github.io/spikard/errors/configuration-error` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/configuration-error",
  "title": "Configuration Error",
  "status": 500,
  "detail": "The server is not configured to process this request",
  "code": "configuration_error"
}
```

## What to do

Look in the log of the server for the setting and correct it. The client cannot do anything.

[All problem codes](../errors.md)
