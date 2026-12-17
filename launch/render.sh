#!/bin/bash
# Renders video.html frame by frame with headless Chrome, then encodes with ffmpeg.
# usage: ./render.sh [fps] [seconds]   (needs: python3 -m http.server 4182 --directory launch)
set -euo pipefail
FPS=${1:-60}; DUR=${2:-17}
cd "$(dirname "$0")"
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
OUT=frames; mkdir -p "$OUT"
N=$(python3 -c "print(round($FPS*$DUR))")
frame() {
  i=$1; f=$(printf "%s/%05d.png" "$OUT" "$i")
  [ -s "$f" ] && return 0
  t=$(python3 -c "print($i/$FPS)")
  "$CHROME" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 \
    --window-size=1920,1080 --virtual-time-budget=800 --user-data-dir="/tmp/corral-vid-$((i % 8))" \
    --screenshot="$f" "http://localhost:4182/video.html?t=$t" >/dev/null 2>&1
}
export -f frame; export OUT FPS CHROME
seq 0 $((N - 1)) | xargs -P 8 -n 1 bash -c 'frame "$0"'
ffmpeg -y -loglevel error -framerate "$FPS" -i "$OUT/%05d.png" -i audio/soft-rhodes.wav -c:v libx264 -preset slow -crf 14 -pix_fmt yuv420p -c:a aac -b:a 256k -shortest -movflags +faststart corral-launch.mp4
echo "made corral-launch.mp4 ($N frames)"
