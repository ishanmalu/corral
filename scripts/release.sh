#!/bin/sh
# Builds the universal Corral.app + DMG. With a Developer ID certificate in the
# keychain it is signed and notarized; without one it is ad-hoc signed (runs on
# this Mac, others see a warning). Setup, once: see RELEASING.md.
#
# The Apple password stays in the keychain, under the notarytool profile "corral"
# (or $NOTARY_PROFILE). It is never in this repo or in the environment.
set -eu
cd "$(dirname "$0")/.."

PROFILE=${NOTARY_PROFILE:-corral}
ID=${APPLE_SIGNING_IDENTITY:-$(security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application: .*\)"$/\1/p' | head -1)}

if [ -n "$ID" ]; then
  # Find out before the long build, not after it.
  xcrun notarytool history --keychain-profile "$PROFILE" >/dev/null || {
    echo "No working notary login. Run: xcrun notarytool store-credentials $PROFILE" >&2; exit 1; }
  export APPLE_SIGNING_IDENTITY="$ID"
  echo "Building a signed and notarized release as: $ID"
else
  echo "No Developer ID certificate: building an ad-hoc signed release (runs on this Mac; others will see a warning)."
fi

VERSION=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' src-tauri/tauri.conf.json)
APP=target/universal-apple-darwin/release/bundle/macos/Corral.app
DMG=target/universal-apple-darwin/release/bundle/dmg/Corral_${VERSION}_universal.dmg

bun run release

if [ -z "$ID" ]; then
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
if [ -n "$ID" ]; then
  codesign --verify --strict "$DMG"
  # Apple checks the DMG and the app in it together. notarytool exits 0 on a rejection too, so read the status.
  OUT=$(xcrun notarytool submit "$DMG" --keychain-profile "$PROFILE" --wait)
  echo "$OUT"
  case "$OUT" in *"status: Accepted"*) ;; *)
    echo "Apple did not accept it. Details: xcrun notarytool log <id above> --keychain-profile $PROFILE" >&2; exit 1 ;;
  esac
  xcrun stapler staple "$DMG"
  xcrun stapler staple "$APP"
  spctl --assess --type open --context context:primary-signature --verbose "$DMG"
  spctl --assess --type execute --verbose "$APP"
  echo "Gatekeeper accepts the DMG and the app, and both carry Apple's ticket."
fi
echo "App: $APP"
echo "DMG: $DMG"
