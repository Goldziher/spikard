<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# Gateway Timeout

An upstream service did not answer in time; Spikard itself never sends this code.

| Member | Value |
| --- | --- |
| `code` | `gateway_timeout` |
| `status` | `504` |
| `type` | `https://goldziher.github.io/spikard/errors/gateway-timeout` |

## Example

```json
{
  "type": "https://goldziher.github.io/spikard/errors/gateway-timeout",
  "title": "Gateway Timeout",
  "status": 504,
  "detail": "The payment service did not answer in time",
  "code": "gateway_timeout"
}
```

## What to do

Send the request again later. A handler sends this code when a service that it calls is too slow.

[All problem codes](../errors.md)
