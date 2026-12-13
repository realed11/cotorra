#!/bin/bash
# Builds Cotorra as it is published: optimised, signed, with the disk image
# and the files the in-app updater reads.
#
#   APPLE_SIGNING_IDENTITY="Developer ID Application: …" scripts/release.sh
#
# Notarisation runs inside `tauri build` when its credentials are set:
# APPLE_API_ISSUER, APPLE_API_KEY and APPLE_API_KEY_PATH (an App Store Connect
# key), or APPLE_ID, APPLE_PASSWORD and APPLE_TEAM_ID. Without them, or with
# an identity that is not a Developer ID, the build only opens on this Mac.
# The disk image is notarised here, and only with the App Store Connect key.
#
# Updates are signed with the key whose public half is in tauri.conf.json.
# TAURI_SIGNING_PRIVATE_KEY is the path to it (default
# ~/.tauri/cotorra-updater.key). Lose that key and installed copies can no
# longer be updated.
#
# Prints what to upload and what to change in the Homebrew tap. Nothing is
# published from here.
set -euo pipefail
# A CDPATH would make `cd` print the folder it picked into the paths below.
unset CDPATH

if [ -z "${APPLE_SIGNING_IDENTITY:-}" ]; then
    echo "error: set APPLE_SIGNING_IDENTITY (see: security find-identity -v -p codesigning)" >&2
    exit 1
fi

# The key is handed to Tauri as a path, so its text never enters the
# environment of the build's child processes.
key=${TAURI_SIGNING_PRIVATE_KEY:-$HOME/.tauri/cotorra-updater.key}
if [ ! -f "$key" ]; then
    echo "error: no update signing key at $key (TAURI_SIGNING_PRIVATE_KEY is its path)" >&2
    exit 1
fi
key=$(cd "$(dirname "$key")" && pwd)/$(basename "$key")
export TAURI_SIGNING_PRIVATE_KEY="$key"
export TAURI_SIGNING_PRIVATE_KEY_PASSWORD="${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}"

cd "$(dirname "$0")/.."

# The version, the repository the app asks for updates and the public key it
# checks them with all come from the one config the app is built from.
conf() {
    bun -e '
        const c = await Bun.file("src-tauri/tauri.conf.json").json();
        const endpoint = c.plugins.updater.endpoints[0];
        const repo = endpoint.match(/^https:\/\/github\.com\/([^/]+\/[^/]+)\/releases\/latest\/download\/latest\.json$/);
        const version = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(c.version) && c.version;
        const value = { version, repo: repo && repo[1], pubkey: c.plugins.updater.pubkey }[process.argv[1]];
        if (!value) process.exit(1);
        console.log(value);
    ' "$1"
}
unusable() {
    echo "error: tauri.conf.json has no usable $1" >&2
    exit 1
}
version=$(conf version) || unusable "version (expected like 1.2.3)"
repo=$(conf repo) || unusable "updater endpoint (expected a GitHub releases/latest/download/latest.json address)"
pubkey=$(conf pubkey) || unusable "updater public key"

# File names in panic locations survive stripping. Encoded flags also work
# with spaces in the path. Cargo gives these precedence over RUSTFLAGS.
flags=${CARGO_ENCODED_RUSTFLAGS-${RUSTFLAGS:-}}
if [ -z "${CARGO_ENCODED_RUSTFLAGS+x}" ]; then
    flags=${flags// /$'\x1f'}
fi
for prefix in "$HOME" "${CARGO_HOME:-$HOME/.cargo}" "$PWD"; do
    flags="${flags:+$flags$'\x1f'}--remap-path-prefix=$prefix=."
done
export CARGO_ENCODED_RUSTFLAGS="$flags"
# The speech and Opus libraries also embed __FILE__ in native assertions.
for prefix in "$HOME" "${CARGO_HOME:-$HOME/.cargo}"; do
    export CFLAGS="${CFLAGS:+$CFLAGS }-ffile-prefix-map=$prefix=."
    export OBJCFLAGS="${OBJCFLAGS:+$OBJCFLAGS }-ffile-prefix-map=$prefix=."
    export CXXFLAGS="${CXXFLAGS:+$CXXFLAGS }-ffile-prefix-map=$prefix=."
done
scripts/check-binary-paths.sh src-tauri/binaries/llama-server-aarch64-apple-darwin

bun run tauri build --bundles app,dmg \
    --config '{"bundle":{"createUpdaterArtifacts":true}}'

bundle=src-tauri/target/release/bundle
app=$bundle/macos/Cotorra.app
archive=$bundle/macos/Cotorra.app.tar.gz
dmg=$bundle/dmg/Cotorra_${version}_aarch64.dmg
scripts/check-binary-paths.sh "$app/Contents/MacOS/"{cotorra,llama-server}
for file in "$archive" "$archive.sig" "$dmg"; do
    if [ ! -s "$file" ]; then
        echo "error: the build left no $file" >&2
        exit 1
    fi
done

# A minisign key or signature is a comment line and a base64 line that holds
# two bytes of algorithm and then the eight of the key's id. Tauri only warns
# when it signs with a key other than the configured one, and an update
# signed that way is refused by every installed copy.
key_id() {
    local line id
    # Every stage reads its whole input, so with pipefail a decode that
    # fails part-way fails the lot instead of leaving a plausible id behind.
    line=$(base64 -d | sed -n 2p) || return 1
    id=$(printf %s "$line" | base64 -d | xxd -p | tr -d '\n' | cut -c5-20) || return 1
    [[ $id =~ ^[0-9a-f]{16}$ ]] || return 1
    printf %s "$id"
}
signature=$(cat "$archive.sig")
signed_with=$(printf %s "$signature" | key_id) || signed_with=unreadable
expected=$(printf %s "$pubkey" | key_id) || unusable "updater public key"
if [ "$signed_with" != "$expected" ]; then
    echo "error: the update is signed with key '$signed_with', but the app checks with '$expected'" >&2
    exit 1
fi

# What the updater fetches: the version on offer, where its archive is and
# the signature the app checks against its built-in public key.
cat > "$bundle/latest.json" <<EOF
{
  "version": "$version",
  "pub_date": "$(date -u +%Y-%m-%dT%H:%M:%SZ)",
  "platforms": {
    "darwin-aarch64": {
      "signature": "$signature",
      "url": "https://github.com/$repo/releases/download/v$version/Cotorra.app.tar.gz"
    }
  }
}
EOF

# `tauri build` notarises the app and leaves the disk image around it
# unknown to Apple, which Gatekeeper rejects when asked about the image.
if [ -n "${APPLE_API_KEY_PATH:-}" ]; then
    if ! xcrun stapler validate "$app" >/dev/null 2>&1; then
        echo "error: the App Store Connect key is set, but the app has no notarisation ticket" >&2
        exit 1
    fi
    echo "Notarising $dmg (waits for Apple)"
    if ! answer=$(xcrun notarytool submit "$dmg" --wait --output-format json \
        --key "$APPLE_API_KEY_PATH" --key-id "${APPLE_API_KEY:-}" --issuer "${APPLE_API_ISSUER:-}"); then
        echo "error: the disk image could not be submitted to Apple: $answer" >&2
        exit 1
    fi
    status=$(printf %s "$answer" | bun -e 'console.log(JSON.parse(await Bun.stdin.text()).status)') || status=unreadable
    if [ "$status" != Accepted ]; then
        echo "error: Apple did not accept the disk image: $answer" >&2
        exit 1
    fi
    xcrun stapler staple "$dmg"
fi

signed_by=$(codesign -dvv "$app" 2>&1)
if [[ $signed_by != *"Authority=Developer ID Application"* ]]; then
    echo "warning: not signed with a Developer ID: this build opens only on this Mac" >&2
fi
if ! xcrun stapler validate "$app" >/dev/null 2>&1; then
    echo "warning: no notarisation ticket is stapled to the app: other Macs will refuse it unless Apple notarised it and they are online" >&2
elif ! xcrun stapler validate "$dmg" >/dev/null 2>&1; then
    echo "warning: the disk image has no notarisation ticket stapled (APPLE_API_ISSUER, APPLE_API_KEY and APPLE_API_KEY_PATH notarise it here)" >&2
fi

# The website and the READMEs link to the image of the latest release under a
# name that does not change with the version. Copied last, so it carries the
# stapled ticket.
unversioned=$bundle/dmg/Cotorra.dmg
cp "$dmg" "$unversioned"
checksum=$(shasum -a 256 "$dmg" | cut -d' ' -f1)

echo "Built Cotorra $version. To publish:"
echo "  gh release create v$version --repo $repo --draft --generate-notes \\"
echo "    \"$dmg\" \"$unversioned\" \"$archive\" \"$bundle/latest.json\""
echo "Once it is public, in Casks/cotorra.rb of ${repo%%/*}/homebrew-cotorra:"
echo "  version \"$version\""
echo "  sha256 \"$checksum\""
