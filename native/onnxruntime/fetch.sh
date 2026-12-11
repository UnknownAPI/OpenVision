#!/usr/bin/env bash
# Fetches the pinned ONNX Runtime release archive for this platform from
# Microsoft's GitHub release, verifies its size and SHA-256 against
# manifest.json, and unpacks it under native/onnxruntime/dist/<platform>.
# Run it explicitly; nothing in OpenVision's build or run downloads anything.
#
#   native/onnxruntime/fetch.sh [platform]     # e.g. windows-x64, linux-x64, macos-arm64
#
# Prints the library path on success; `. native/onnxruntime/env.sh` then
# points ORT_DYLIB_PATH at it.
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
manifest="$here/manifest.json"

platform="${1:-}"
if [ -z "$platform" ]; then
  case "$(uname -s)-$(uname -m)" in
    MINGW*-x86_64|MSYS*-x86_64|CYGWIN*-x86_64) platform=windows-x64 ;;
    MINGW*-aarch64|MSYS*-aarch64) platform=windows-arm64 ;;
    Linux-x86_64) platform=linux-x64 ;;
    Linux-aarch64) platform=linux-aarch64 ;;
    Darwin-arm64) platform=macos-arm64 ;;
    *) echo "no pinned ONNX Runtime archive for $(uname -s)-$(uname -m)" >&2; exit 2 ;;
  esac
fi

field() { node -e 'const m=require(process.argv[1]);const a=m.archives[process.argv[2]];if(!a){process.exit(3)}process.stdout.write(String(process.argv[3]==="version"?(a.version||m.version):a[process.argv[3]]))' "$manifest" "$platform" "$1"; }
version="$(field version)" || { echo "platform '$platform' is not in manifest.json" >&2; exit 2; }
file="$(field file)"; size="$(field size)"; sha="$(field sha256)"; library="$(field library)"

dist="$here/dist/$platform"
cache="$here/dist/archives"
mkdir -p "$cache"
archive="$cache/$file"

verify() {
  [ -f "$archive" ] || return 1
  actual_size="$(wc -c < "$archive" | tr -d ' ')"
  [ "$actual_size" = "$size" ] || { echo "size $actual_size, expected $size" >&2; return 1; }
  if command -v sha256sum >/dev/null; then actual="$(sha256sum "$archive" | cut -d' ' -f1)"
  else actual="$(shasum -a 256 "$archive" | cut -d' ' -f1)"; fi
  [ "$actual" = "$sha" ] || { echo "sha256 $actual, expected $sha" >&2; return 1; }
}

if ! verify 2>/dev/null; then
  url="https://github.com/microsoft/onnxruntime/releases/download/v$version/$file"
  echo "fetching $url" >&2
  curl --fail --location --silent --show-error --output "$archive.part" "$url"
  mv "$archive.part" "$archive"
  if ! verify; then rm -f "$archive"; echo "verification failed: $file removed" >&2; exit 2; fi
fi

rm -rf "$dist"; mkdir -p "$dist"
case "$file" in
  *.zip)
    # unzip is not on every Windows runner image: fall back to Windows'
    # own bsdtar, then to PowerShell.
    if command -v unzip >/dev/null; then
      unzip -q "$archive" -d "$dist"
    elif [ -n "${SYSTEMROOT:-}" ] && [ -x "$SYSTEMROOT/System32/tar.exe" ]; then
      "$SYSTEMROOT/System32/tar.exe" -xf "$archive" -C "$dist"
    else
      powershell -NoProfile -Command "Expand-Archive -LiteralPath '$archive' -DestinationPath '$dist' -Force"
    fi ;;
  *.tgz) tar -xzf "$archive" -C "$dist" ;;
esac
root="$dist/${file%.*}"
[ -f "$root/$library" ] || { echo "library $library missing from $file" >&2; exit 2; }
echo "$root/$library"
