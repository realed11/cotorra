#!/bin/sh
# Builds Cotorra as it is published: optimised, signed, with the disk image
# and the files the in-app updater reads.
#
#   APPLE_SIGNING_IDENTITY="Developer ID Application: …" scripts/release.sh
#
# Notarisation runs inside `tauri build` when its credentials are set:
# APPLE_API_ISSUER, APPLE_API_KEY and APPLE_API_KEY_PATH (an App Store Connect
# key), or APPLE_ID, APPLE_PASSWORD and APPLE_TEAM_ID. Without them, or with
# an identity that is not a Developer ID, the build only opens on this Mac.
#
# Updates are signed with the key whose public half is in tauri.conf.json.
# TAURI_SIGNING_PRIVATE_KEY names it (a path or the key itself); the default
# is ~/.tauri/cotorra-updater.key. Lose that key and installed copies can no
# longer be updated.
#
# Prints what to upload. Nothing is published from here.
set -eu
cd "$(dirname "$0")/.."

if [ -z "${APPLE_SIGNING_IDENTITY:-}" ]; then
    echo "error: set APPLE_SIGNING_IDENTITY (see: security find-identity -v -p codesigning)" >&2
    exit 1
fi

: "${TAURI_SIGNING_PRIVATE_KEY:=$HOME/.tauri/cotorra-updater.key}"
: "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:=}"
if [ -f "$TAURI_SIGNING_PRIVATE_KEY" ]; then
    TAURI_SIGNING_PRIVATE_KEY=$(cat "$TAURI_SIGNING_PRIVATE_KEY")
fi
if [ -z "$TAURI_SIGNING_PRIVATE_KEY" ]; then
    echo "error: no update signing key (TAURI_SIGNING_PRIVATE_KEY)" >&2
    exit 1
fi
export TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD

version=$(sed -n 's/^  "version": "\(.*\)",$/\1/p' src-tauri/tauri.conf.json)
repo=${COTORRA_RELEASE_REPO:-realed11/cotorra}

bun run tauri build --bundles app,dmg \
    --config '{"bundle":{"createUpdaterArtifacts":true}}'

bundle=src-tauri/target/release/bundle
archive=$bundle/macos/Cotorra.app.tar.gz
dmg=$(ls "$bundle"/dmg/*.dmg)

# What the updater fetches: the version on offer, where its archive is and
# the signature the app checks against its built-in public key.
cat > "$bundle/latest.json" <<EOF
{
  "version": "$version",
  "pub_date": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "platforms": {
    "darwin-aarch64": {
      "signature": "$(cat "$archive.sig")",
      "url": "https://github.com/$repo/releases/download/v$version/Cotorra.app.tar.gz"
    }
  }
}
EOF

case "$APPLE_SIGNING_IDENTITY" in
"Developer ID Application"*) ;;
*) echo "warning: not signed with a Developer ID: this build opens only on this Mac" >&2 ;;
esac
if ! xcrun stapler validate "$bundle/macos/Cotorra.app" >/dev/null 2>&1; then
    echo "warning: not notarised: other Macs will refuse to open it" >&2
fi

echo "Built Cotorra $version. To publish:"
echo "  gh release create v$version --repo $repo --draft --generate-notes \\"
echo "    \"$dmg\" \"$archive\" \"$bundle/latest.json\""
