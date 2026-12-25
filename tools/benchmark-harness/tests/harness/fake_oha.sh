#!/bin/sh
# Stands in for oha: checks that the list of URLs exists, and reports 1000 requests that got status 200.
set -eu

for last in "$@"; do :; done
test -s "$last"

cat <<'JSON'
{
  "summary": { "successRate": 1.0, "total": 2.0, "requestsPerSec": 500.0 },
  "latencyPercentiles": { "p50": 0.001, "p90": 0.002, "p99": 0.004, "p99.9": 0.008 },
  "statusCodeDistribution": { "200": 1000 },
  "errorDistribution": {}
}
JSON
