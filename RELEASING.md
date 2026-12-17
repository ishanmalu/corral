# Releasing Corral

## Once your Apple Developer ID is approved

1. In Xcode → Settings → Accounts, add your Apple ID, then **Manage Certificates → + → Developer ID Application**.
   Check it's there:
   ```bash
   security find-identity -v -p codesigning
   ```
2. Create an app-specific password at [appleid.apple.com](https://appleid.apple.com) (Sign-In and Security → App-Specific Passwords).
3. Put these in your shell profile (never in this repo):
   ```bash
   export APPLE_SIGNING_IDENTITY="Developer ID Application: Your Name (TEAMID)"
   export APPLE_ID="you@example.com"
   export APPLE_PASSWORD="xxxx-xxxx-xxxx-xxxx"
   export APPLE_TEAM_ID="TEAMID"
   ```
4. Build, sign and notarize:
   ```bash
   scripts/release.sh
   ```
   Tauri signs with the hardened runtime and sends the build to Apple's notary service during the build. The script then
   checks that Gatekeeper accepts the app and that the notarization ticket is stapled.
5. Publish the download page as before: `scripts/publish-site.sh --prod`.

Until then, `scripts/release.sh` makes an ad-hoc signed build that runs on your Mac. On other Macs it shows a
"can't be opened" warning, and the DMG copy has the bundler's incomplete signature.

## Auto-update (after signing works)

Tauri's updater checks a small JSON file for new versions and only installs updates signed with your own update
key, which is separate from the Apple certificate.

1. Generate the key pair once and keep the private key secret (a password manager, not this repo):
   ```bash
   bun tauri signer generate -w ~/.tauri/corral.key
   ```
2. Add `tauri-plugin-updater`, put the **public** key and an endpoint (for example
   `https://getcorral.vercel.app/latest.json`) in `src-tauri/tauri.conf.json` under `plugins.updater`, and set
   `bundle.createUpdaterArtifacts` to `true`.
3. Release with `TAURI_SIGNING_PRIVATE_KEY` (and its password) set, then upload the `.app.tar.gz`, its `.sig` and
   `latest.json` next to the DMG.

Ask Claude to wire step 2 once the key exists; it's a small change but needs your public key.
