#!/usr/bin/env bash
# End-to-end: generate a real log with injected anomalies, then check the real
# binary finds them, keeps memory flat, and renders a screen.
set -uo pipefail

BIN="${BIN:-target/release/logpulse}"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
CHECKS=0
FAILS=0
OUT=""
STATUS=0

check() {
  CHECKS=$((CHECKS + 1))
  if eval "$2"; then
    printf 'ok %02d  %s\n' "$CHECKS" "$1"
  else
    printf 'FAIL %02d  %s\n' "$CHECKS" "$1"
    FAILS=$((FAILS + 1))
  fi
}

set -e
echo "binary: $("$BIN" --version)"

python3 scripts/genlog.py --out "$WORK/dirty.log" --minutes 30 --per-minute 2000 \
  --error-minute 12 --latency-minute 18 --quiet-minute 25
python3 scripts/genlog.py --out "$WORK/clean.log" --minutes 20 --per-minute 2000
python3 scripts/genlog.py --out "$WORK/json.log" --minutes 20 --per-minute 500 --format json
printf 'not a log line\n\n{"broken":\n10.0.0.1 - - [99/Xxx/2026:00:00:00 +0000] "GET / HTTP/1.1" 200 1\n' > "$WORK/garbage.log"

SIZE=$(wc -c < "$WORK/dirty.log")
LINES=$(wc -l < "$WORK/dirty.log")

OUT="$("$BIN" stats "$WORK/dirty.log" --format nginx --report-rss)"
PARSED=$(printf '%s\n' "$OUT" | awk '/^parsed:/ {print $2}')
RSS=$(printf '%s\n' "$OUT" | awk '/^peak_rss_kb:/ {print $2}')
check "every generated line is parsed" '[ "$PARSED" = "$LINES" ]'
check "peak memory stays under 80 MB for a ${SIZE}-byte file" '[ -n "$RSS" ] && [ "$RSS" -lt 81920 ]'

OUT="$("$BIN" detect "$WORK/dirty.log" --format nginx)"
check "the injected error minute is flagged" 'printf "%s" "$OUT" | grep -q "error spike"'
check "the injected latency minute is flagged" 'printf "%s" "$OUT" | grep -q "latency spike"'
check "the quiet minute is flagged" 'printf "%s" "$OUT" | grep -q "traffic drop"'

set +e
"$BIN" detect "$WORK/dirty.log" --format nginx --fail-on-finding > /dev/null 2>&1
STATUS=$?
set -e
check "--fail-on-finding exits 1 when something is flagged" '[ "$STATUS" -eq 1 ]'

OUT="$("$BIN" detect "$WORK/clean.log" --format nginx)"
check "a clean log reports no anomalies" 'printf "%s" "$OUT" | grep -q "no anomalies"'

OUT="$("$BIN" stats "$WORK/json.log" --format json)"
JSON_ERRORS=$(printf '%s\n' "$OUT" | awk '/^errors:/ {print $2}')
check "JSON logs parse and their errors are counted" '[ "$JSON_ERRORS" -ge 0 ] && printf "%s" "$OUT" | awk "/^parsed:/ {exit !(\$2==10000)}"'

OUT="$("$BIN" stats "$WORK/garbage.log" --format auto)"
UNPARSED=$(printf '%s\n' "$OUT" | awk '/^unparsed:/ {print $2}')
check "unparseable lines are counted, not fatal" '[ "$UNPARSED" = "3" ]'

OUT="$("$BIN" print "$WORK/dirty.log" --format nginx)"
check "the screen renders with the totals on it" 'printf "%s" "$OUT" | grep -q "logpulse" && printf "%s" "$OUT" | grep -q "lines,"'

set +e
"$BIN" stats "$WORK/missing.log" > /dev/null 2>&1
STATUS=$?
set -e
check "a missing file is a clean failure" '[ "$STATUS" -eq 2 ]'

echo "----"
echo "e2e: $CHECKS checks, $FAILS failures (fixture $LINES lines, $SIZE bytes)"
[ "$FAILS" -eq 0 ]
