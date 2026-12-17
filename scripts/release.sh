#!/bin/sh
# Builds the universal Corral.app + DMG, signed and notarized when your Apple
# Developer ID is set up, ad-hoc signed (for this Mac only) when it isn't.
#
# Signed + notarized (Tauri reads these and does both during the build):
#   export APPLE_SIGNING_IDENTITY="Developer ID Application: Your Name (TEAMID)"
#   export APPLE_ID="you@example.com"
#   export APPLE_PASSWORD="xxxx-xxxx-xxxx-xxxx"   # app-specific password, appleid.apple.com
#   export APPLE_TEAM_ID="TEAMID"
#   scripts/release.sh
#
# Keep these in your shell profile or a password manager, never in this repo.
set -eu
cd "$(dirname "$0")/.."

if [ -n "${APPLE_SIGNING_IDENTITY:-}" ]; then
  if ! security find-identity -v -p codesigning | grep -q "$APPLE_SIGNING_IDENTITY"; then
    echo "Signing identity not in your keychain: $APPLE_SIGNING_IDENTITY" >&2
    echo "Install the Developer ID certificate from developer.apple.com first." >&2
    exit 1
  fi
  for v in APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID; do
    eval "val=\${$v:-}"
    [ -n "$val" ] || { echo "Set $v to notarize (see the top of this script)." >&2; exit 1; }
  done
  echo "Building signed + notarized release as: $APPLE_SIGNING_IDENTITY"
else
  echo "No APPLE_SIGNING_IDENTITY: building an ad-hoc signed release (runs on this Mac; others will see a warning)."
fi

bun run release

APP=target/universal-apple-darwin/release/bundle/macos/Corral.app
DMG=$(ls target/universal-apple-darwin/release/bundle/dmg/Corral_*_universal.dmg)

if [ -z "${APPLE_SIGNING_IDENTITY:-}" ]; then
  # The bundler's ad-hoc signature doesn't cover the app's resources; redo it.
  codesign --force --deep --sign - "$APP"
  # Repack the DMG so the copy people download carries the complete signature.
  STAGE=$(mktemp -d)
  cp -R "$APP" "$STAGE/" && ln -s /Applications "$STAGE/Applications"
  hdiutil create -quiet -volname Corral -srcfolder "$STAGE" -ov -format UDZO "$DMG"
  rm -r "$STAGE"
fi

codesign --verify --deep --strict "$APP"
echo "Signature OK"
if [ -n "${APPLE_SIGNING_IDENTITY:-}" ]; then
  spctl --assess --type execute --verbose "$APP"
  xcrun stapler validate "$APP"
  echo "Gatekeeper accepts it and the notarization ticket is stapled."
fi
echo "App: $APP"
echo "DMG: $DMG"
