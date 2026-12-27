#!/bin/sh
# Packs the package as published, with the C library of every platform.
#
# Usage, in bindings/dotnet: ci/pack.sh LIBS OUT
#   LIBS  a folder holding target/<target>/dist/<library> for each platform, as the C library's
#         build writes them
#   OUT   the folder the .nupkg is written to
set -eu
libs=$(cd "$1" && pwd)
out=$2
runtimes=$(mktemp -d)
for entry in \
    linux-x64:x86_64-unknown-linux-gnu:libhtm.so \
    linux-arm64:aarch64-unknown-linux-gnu:libhtm.so \
    linux-musl-x64:x86_64-unknown-linux-musl:libhtm.so \
    linux-musl-arm64:aarch64-unknown-linux-musl:libhtm.so \
    osx-x64:x86_64-apple-darwin:libhtm.dylib \
    osx-arm64:aarch64-apple-darwin:libhtm.dylib \
    win-x64:x86_64-pc-windows-msvc:htm.dll \
    win-arm64:aarch64-pc-windows-msvc:htm.dll
do
    rid=${entry%%:*}
    rest=${entry#*:}
    target=${rest%%:*}
    file=${rest#*:}
    mkdir -p "$runtimes/$rid/native"
    cp "$libs/target/$target/dist/$file" "$runtimes/$rid/native/"
done
dotnet pack src/Oxylabs.HtmlToMarkdownConverter -c Release \
    -p:HtmNativeRuntimesDir="$runtimes" -o "$out"
