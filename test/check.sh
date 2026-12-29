#!/bin/sh
# usage: check.sh macstrace source.c program
# Traces the program using the ARGS in its source, and checks that each EXPECT is in the trace.
args=$(sed -n 's|^// ARGS: ||p' "$2")
trace=$("$1" $args "$3" 2>&1 >/dev/null)
missing=$(sed -n 's|^// EXPECT: ||p' "$2" | while IFS= read -r expected; do
    printf '%s\n' "$trace" | grep -qF -e "$expected" || printf '  missing: %s\n' "$expected"
done)
if [ -n "$missing" ]; then
    printf 'FAIL %s\n%s\n  trace:\n%s\n' "$2" "$missing" "$trace"
    exit 1
fi
echo "ok   $2"
