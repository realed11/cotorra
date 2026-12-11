#!/usr/bin/env bash
# Builds the `llama-server` sidecar that runs the local cleanup model.
#
# The LLM runs in its own process because the app already links
# transcribe-cpp's patched ggml statically, and a second ggml in the same
# binary clashes. Tauri bundles the result as an `externalBin`
# (src-tauri/tauri.conf.json), so the file name carries the target triple.
#
#     scripts/build-llama-server.sh
#
# Needs git, cmake and the Xcode command line tools. The build is static (no
# dylibs to ship or sign) and uses Metal; nothing is downloaded besides the
# llama.cpp sources. Sources and objects stay in src-tauri/target/llama-cpp,
# so a second run only relinks. JOBS=<n> sets the build's parallelism.

set -euo pipefail

# Bump both together. The commit is checked because a tag can be moved.
LLAMA_CPP_TAG="b12774"
LLAMA_CPP_COMMIT="171527522610996f5f0acf12334e185156ca8f44"
LLAMA_CPP_REPO="https://github.com/ggml-org/llama.cpp"

TARGET_TRIPLE="aarch64-apple-darwin"
# Matches bundle.macOS.minimumSystemVersion in tauri.conf.json.
DEPLOYMENT_TARGET="14.0"

if [[ "$(uname -s)" != "Darwin" || "$(uname -m)" != "arm64" ]]; then
  echo "error: the sidecar is only built on macOS for Apple Silicon" >&2
  exit 1
fi
for tool in git cmake xcrun; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "error: $tool is required (brew install $tool)" >&2
    exit 1
  fi
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="$ROOT/src-tauri/target/llama-cpp"
SRC="$WORK/src-$LLAMA_CPP_TAG"
BUILD="$WORK/build-$LLAMA_CPP_TAG"
OUT_DIR="$ROOT/src-tauri/binaries"
OUT="$OUT_DIR/llama-server-$TARGET_TRIPLE"

mkdir -p "$WORK" "$OUT_DIR"

if [[ ! -d "$SRC/.git" ]]; then
  echo "==> Fetching llama.cpp $LLAMA_CPP_TAG"
  git clone --quiet --depth 1 --branch "$LLAMA_CPP_TAG" "$LLAMA_CPP_REPO" "$SRC"
fi
actual_commit="$(git -C "$SRC" rev-parse HEAD)"
if [[ "$actual_commit" != "$LLAMA_CPP_COMMIT" ]]; then
  echo "error: $SRC is at $actual_commit, expected $LLAMA_CPP_COMMIT ($LLAMA_CPP_TAG)." >&2
  echo "       Delete that directory and run this script again." >&2
  exit 1
fi

echo "==> Configuring"
# - BUILD_SHARED_LIBS=OFF: one self-contained executable.
# - GGML_NATIVE=OFF: runs on every Apple Silicon chip, not only this one.
# - GGML_OPENMP=OFF: a Homebrew libomp would otherwise be linked dynamically.
# - LLAMA_OPENSSL=OFF, no UI: the server only answers the app on loopback.
# Strip leaves __FILE__ strings intact. Keep the path inside llama.cpp,
# without the absolute path to the checkout, in all four source languages.
map="-ffile-prefix-map=\"$WORK\"=llama-cpp"
cmake -S "$SRC" -B "$BUILD" \
  -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_C_FLAGS="$map" \
  -DCMAKE_CXX_FLAGS="$map" \
  -DCMAKE_OBJC_FLAGS="$map" \
  -DCMAKE_OBJCXX_FLAGS="$map" \
  -DCMAKE_OSX_ARCHITECTURES=arm64 \
  -DCMAKE_OSX_DEPLOYMENT_TARGET="$DEPLOYMENT_TARGET" \
  -DBUILD_SHARED_LIBS=OFF \
  -DGGML_METAL=ON \
  -DGGML_METAL_EMBED_LIBRARY=ON \
  -DGGML_NATIVE=OFF \
  -DGGML_OPENMP=OFF \
  -DLLAMA_OPENSSL=OFF \
  -DLLAMA_BUILD_UI=OFF \
  -DLLAMA_USE_PREBUILT_UI=OFF \
  -DLLAMA_CONNECT=OFF \
  -DLLAMA_BUILD_APP=OFF \
  -DLLAMA_BUILD_TESTS=OFF \
  -DLLAMA_BUILD_EXAMPLES=OFF \
  -DLLAMA_BUILD_TOOLS=ON \
  -DLLAMA_BUILD_SERVER=ON \
  >"$WORK/configure.log" 2>&1 || {
  tail -n 40 "$WORK/configure.log" >&2
  echo "error: cmake configure failed (full log: $WORK/configure.log)" >&2
  exit 1
}

echo "==> Building llama-server (a few minutes the first time)"
cmake --build "$BUILD" --target llama-server --config Release -j "${JOBS:-4}" \
  >"$WORK/build.log" 2>&1 || {
  tail -n 40 "$WORK/build.log" >&2
  echo "error: build failed (full log: $WORK/build.log)" >&2
  exit 1
}

BUILT="$BUILD/bin/llama-server"
if [[ ! -x "$BUILT" ]]; then
  echo "error: the build did not produce $BUILT" >&2
  exit 1
fi

# A dylib outside the system would have to be bundled and signed too.
non_system="$(otool -L "$BUILT" | tail -n +2 | awk '{print $1}' |
  grep -Ev '^(/usr/lib/|/System/Library/)' || true)"
if [[ -n "$non_system" ]]; then
  echo "error: llama-server links libraries the app does not ship:" >&2
  echo "$non_system" >&2
  exit 1
fi

cp "$BUILT" "$OUT.tmp"
strip -x "$OUT.tmp"
# Ad-hoc here; `tauri build` signs it again with the bundle's identity.
codesign --force --sign - "$OUT.tmp"
"$ROOT/scripts/check-binary-paths.sh" "$OUT.tmp"
mv "$OUT.tmp" "$OUT"

echo "==> $OUT"
"$OUT" --version 2>&1 | head -n 2
