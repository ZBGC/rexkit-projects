#!/usr/bin/env bash
# Records demo/projects.gif with VHS. Uses a throwaway Rex server and home directory, with made-up
# conversations and a sample agent. With an argument, runs that in place of the recording.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -q
TMP=$(mktemp -d /tmp/rex-demo.XXXXXX)
TMP=$(cd "$TMP" && pwd -P)
trap 'kill "${SERVER:-}" 2>/dev/null || true; rm -rf "$TMP"' EXIT
unset REX_BLOCK REX_SESSION CLAUDE_CONFIG_DIR XDG_CACHE_HOME
export REX_SERVER="unix://$TMP/s"
export PATH="$PWD/demo/sample:$PWD/demo/bin:$PATH"
demo/make-conversations "$TMP"
target/debug/rexkit-projects install "$TMP" >/dev/null
HOME="$TMP" rex server run --listen "$REX_SERVER" --state-dir "$TMP/state" --restore=false \
  --config "$TMP/init.lua" >"$TMP/log" 2>&1 &
SERVER=$!
until rex block types --json 2>/dev/null | grep -q rexkit.projects; do sleep 0.1; done

agent() { # LABEL PROJECT STATE CONVERSATION
  rex window new "$1" --focus=false --shell=none --cwd "$TMP/src/$2" --env "SAMPLE_STATE=$3" -- \
    "$PWD/demo/sample/claude" --resume "$4" >/dev/null
}
rex new demo --shell=none --cwd "$TMP/src/shop-api" --env SAMPLE_STATE=working -- \
  "$PWD/demo/sample/claude" --resume shop-api-0 </dev/null >/dev/null
rex block new --label projects --split=left --ratio 34 dev.rexkit.projects.list >/dev/null
export TMP
if [[ $# -gt 0 ]]; then
  source "$1"
else
  agent migrate shop-api blocked shop-api-1
  agent cart shop-web done shop-web-0
  rex window rename 1 limiter >/dev/null
  vhs demo/projects.tape
fi
