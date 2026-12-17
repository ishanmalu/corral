#!/bin/bash
# Low-quality preview: 12fps, 960x540.
cd "$(dirname "$0")"; mkdir -p draft
CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
one() { i=$1; f=$(printf "draft/%05d.png" "$i"); t=$(python3 -c "print($i/20)")
  "$CHROME" --headless=new --disable-gpu --hide-scrollbars --force-device-scale-factor=1 --window-size=1920,1080 --virtual-time-budget=500 --user-data-dir="/tmp/corral-vid-d$((i % 8))" --screenshot="$f" "http://localhost:4182/video.html?t=$t" >/dev/null 2>&1; }
export -f one; export CHROME
seq 0 371 | xargs -P 8 -n 1 bash -c 'one "$0"'
ffmpeg -y -loglevel error -framerate 20 -i draft/%05d.png -vf scale=960:540,fps=30 -c:v libx264 -crf 26 -pix_fmt yuv420p corral-launch-preview.mp4
