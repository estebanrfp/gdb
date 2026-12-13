#!/usr/bin/env bash
# A full GenosDB peer from plain shell — no linking, no toolchain, no FFI.
#
# Spawns `genosdb serve --rpc` and speaks line-delimited JSON-RPC over its
# stdio: write a line, read lines. Everything any language needs.
#
#   GENOSDB_BIN=/path/to/genosdb ./rpc-peer.sh "buy milk"
#
# Joins the same `todoList` room as examples/todolist.html — the task you
# pass appears in every open browser page. Requires jq. Portable to the
# stock macOS bash 3.2 (hence the fifos instead of coproc).
set -euo pipefail

BIN="${GENOSDB_BIN:-genosdb}"
DB="todoList"
TEXT="${1:-hello from bash via RPC}"

# Two fifos are the process's stdio; fds 4 (write) and 5 (read) are ours.
PIPES="$(mktemp -d)"
mkfifo "$PIPES/in" "$PIPES/out"
"$BIN" --db "$DB" serve --rpc <"$PIPES/in" >"$PIPES/out" 2>/dev/null &
PEER=$!
exec 4>"$PIPES/in" 5<"$PIPES/out"
trap 'exec 4>&- 5<&-; kill "$PEER" 2>/dev/null; rm -rf "$PIPES"' EXIT

send() { printf '%s\n' "$1" >&4; }

# Read peer lines until one matches the jq filter; print that line.
wait_line() {
  local filter="$1" line
  while IFS= read -r line <&5; do
    if jq -e "$filter" <<<"$line" >/dev/null 2>&1; then
      printf '%s\n' "$line"
      return
    fi
  done
}

echo "· joining \"$DB\" through the published relays…"
wait_line 'select(.event == "ready")' >/dev/null

# put — the room's task shape, createdAt included (the examples' canonical
# sort field; the engine orders browser lists by it).
send "$(jq -cn --arg text "$TEXT" --argjson now "$(date +%s)000" \
  '{id: 1, method: "put", params: {value: {text: $text, completed: false, createdAt: $now}}}')"
ID="$(wait_line 'select(.id == 1)' | jq -r '.result.id')"
echo "· task written: $ID (watch it appear in todolist.html)"

# map — the RPC's map takes a filter; sorting is ours (jq), same order as
# the pages show.
send '{"id":2,"method":"map","params":{}}'
echo "· the list:"
wait_line 'select(.id == 2)' |
  jq -r '.result.results | sort_by(.value.createdAt // 0)[] |
         "  [\(if .value.completed then "x" else " " end)] \(.value.text)"'

echo "· live events now (peer-join / peer-leave / channel-message) — Ctrl-C to leave:"
while IFS= read -r line <&5; do
  jq -e 'select(.event)' <<<"$line" 2>/dev/null || true
done
