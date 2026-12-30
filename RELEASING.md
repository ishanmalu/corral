# Releasing Corral

## Set up signing (once)

1. In Xcode → Settings → Accounts, select your Apple Developer team, then **Manage Certificates → + → Developer ID
   Application**. Check it's there:
   ```bash
   security find-identity -v -p codesigning
   ```
2. Create an app-specific password at [account.apple.com](https://account.apple.com) (Sign-In and Security → App-Specific Passwords).
3. Save the notary login in your keychain. It asks for your Apple ID, that password and your Team ID (the code in
   brackets in the certificate's name):
   ```bash
   xcrun notarytool store-credentials corral
   ```

## Release

```bash
scripts/release.sh
```

It builds, signs with the hardened runtime, sends the DMG to Apple, attaches Apple's ticket to the DMG and the app, and
checks that Gatekeeper accepts both. Without a certificate it makes an ad-hoc signed build: other Macs then show a
"can't be opened" warning.

`src-tauri/Entitlements.plist` holds what the hardened runtime would block: the microphone (dictation and voice input in
the agents' CLIs) and Apple events (`osascript` in a terminal). Keep comments out of that file: Apple's parser rejects them.

Then publish the download page: `scripts/publish-site.sh --prod`.

## Auto-update (after signing works)

Tauri's updater checks a small JSON file for new versions and only installs updates signed with your own update
key, which is separate from the Apple certificate.

1. Generate the key pair once and keep the private key secret (a password manager, not this repo):
   ```bash
   bun tauri signer generate -w ~/.tauri/corral.key
   ```
2. Add `tauri-plugin-updater`, put the **public** key and an endpoint (for example
   `https://corral.ishanmalu.dev/latest.json`) in `src-tauri/tauri.conf.json` under `plugins.updater`, and set
   `bundle.createUpdaterArtifacts` to `true`.
3. Release with `TAURI_SIGNING_PRIVATE_KEY` (and its password) set, then upload the `.app.tar.gz`, its `.sig` and
   `latest.json` next to the DMG.
