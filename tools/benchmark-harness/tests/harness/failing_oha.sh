#!/bin/sh
# Stands in for oha: reports 1000 requests, one of which got status 500.
set -eu

"$(dirname "$0")/fake_oha.sh" "$@" | sed 's/{ "200": 1000 }/{ "200": 999, "500": 1 }/'
