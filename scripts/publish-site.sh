#!/bin/sh
# Maintainer only.
# Builds the universal app + DMG and deploys the download page to Vercel.
# Usage: scripts/publish-site.sh          (preview deploy)
#        scripts/publish-site.sh --prod   (production)
set -eu
cd "$(dirname "$0")/.."
scripts/release.sh
cp target/universal-apple-darwin/release/bundle/dmg/Corral_*_universal.dmg site/Corral.dmg
cp src-tauri/icons/128x128@2x.png site/icon.png
echo "Deploying as: $(vercel whoami)"
vercel deploy site --yes "$@"
