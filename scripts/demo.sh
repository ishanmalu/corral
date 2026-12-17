#!/bin/sh
# Starts the UI with fake data (src/devmock.ts) in a fixed-size Chrome app window,
# for screen recordings of the opening animation and the main screens.
#
#   scripts/demo.sh            # 1280x820, like the real app window
#   scripts/demo.sh 1440 900   # custom size
#
# Then record with ⇧⌘5 → "Record Selected Portion" around the window. To replay the
# opening animation, reload the page (⌘R). Ctrl-C stops the dev server.
set -eu
cd "$(dirname "$0")/.."
W=${1:-1280}; H=${2:-820}; PORT=${PORT:-1420}
bun run dev --port "$PORT" --strictPort &
SERVER=$!
trap 'kill $SERVER 2>/dev/null' EXIT INT TERM
until curl -s "http://localhost:$PORT" >/dev/null; do sleep 0.3; done
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
if [ -x "$CHROME" ]; then
  "$CHROME" --user-data-dir="$(mktemp -d)" --app="http://localhost:$PORT" \
    --window-size="$W,$H" --window-position=80,60 --no-first-run >/dev/null 2>&1 &
else
  echo "Open http://localhost:$PORT and size the window to ${W}x${H}."
  open "http://localhost:$PORT"
fi
wait $SERVER
