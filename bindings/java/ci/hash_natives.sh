#!/bin/sh
# Writes the SHA-256 hash of each native library under a folder (native/<platform>/<library>)
# to <library>.sha256 next to it, as the package checks it before loading.
#
# Usage, in bindings/java: ci/hash_natives.sh [FOLDER]   (default: native)
set -eu

folder=${1:-native}
found=0
for library in "$folder"/*/libhtmjni.so "$folder"/*/libhtmjni.dylib "$folder"/*/htmjni.dll; do
    [ -f "$library" ] || continue
    if command -v sha256sum >/dev/null 2>&1; then
        hash=$(sha256sum "$library" | cut -d ' ' -f 1)
    else
        hash=$(shasum -a 256 "$library" | cut -d ' ' -f 1)
    fi
    printf '%s\n' "$hash" > "$library.sha256"
    found=$((found + 1))
done
if [ "$found" -eq 0 ]; then
    echo "no native library under $folder/<platform>/" >&2
    exit 1
fi
