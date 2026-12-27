#!/bin/sh
# Tests the package against one platform's C library (LIBRARY, as HTM_LIBRARY_PATH), then runs a
# program that installs the package from a local feed, without HTM_LIBRARY_PATH.
#
# Usage, in bindings/dotnet: ci/check_package.sh RID LIBRARY [FEED]
#   RID      the runtime identifier, such as linux-musl-x64
#   LIBRARY  the C library for it, as a path relative to bindings/dotnet
#   FEED     a folder holding the package as published (ci/pack.sh); without it, the package
#            is packed here with LIBRARY only
set -eu
rid=$1
library=$2
# On Windows (Git Bash), the Windows form of the path, for .NET.
here=$(pwd -W 2>/dev/null || pwd)
case $library in
    /* | [A-Za-z]:*) absolute=$library ;;
    *) absolute=$here/$library ;;
esac
HTM_LIBRARY_PATH=$absolute dotnet test --solution HtmlToMarkdownConverter.sln -c Release

# A new folder for each run: NuGet does not unpack a version its package folder already holds,
# and a library packed in an earlier run would be packed again.
mkdir -p pack
run=$(mktemp -d pack/run.XXXXXX)
trap 'rm -rf "$run"' EXIT
if [ $# -ge 3 ]; then
    feed=$3
else
    mkdir -p "$run/runtimes/$rid/native" "$run/feed"
    cp "$library" "$run/runtimes/$rid/native/"
    # Relative to the project's folder.
    dotnet pack src/Oxylabs.HtmlToMarkdownConverter -c Release \
        "-p:HtmNativeRuntimesDir=../../$run/runtimes" -o "$run/feed"
    feed=$run/feed
fi

# Its own package folder, so the package just packed is the one installed.
dotnet restore tests/PackageConsumerTest --source "$feed" --packages "$run/packages"
env -u HTM_LIBRARY_PATH dotnet run --no-restore -c Release --project tests/PackageConsumerTest
