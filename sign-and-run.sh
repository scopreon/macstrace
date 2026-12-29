#!/bin/sh
# Ad-hoc signs a binary with the debugger entitlement, then runs it.
entitlements=$(dirname "$0")/debugger.entitlements
if ! output=$(codesign --sign - --force --entitlements "$entitlements" "$1" 2>&1); then
    echo "$output" >&2
    exit 1
fi
exec "$@"
