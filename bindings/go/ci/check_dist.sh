#!/bin/sh
# Builds and runs ci/smoke against a module tree that ci/dist.go wrote, as a user would get it:
# without HTM_LIBRARY_PATH, extracting the embedded library into a new cache folder.
#
# Usage, in bindings/go: ci/check_dist.sh DIST
set -eu
# On Windows (Git Bash), the Windows form of the path, for Go.
dist=$(cd "$1" && { pwd -W 2>/dev/null || pwd; })
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp ci/smoke/go.mod ci/smoke/main.go "$work/"
cd "$work"
go mod edit -replace "github.com/oxylabs/html-to-markdown-converter-go=$dist"
go mod tidy
# A new user cache folder (a new home folder; on Windows, a new LOCALAPPDATA), so the library is
# extracted, not taken from an earlier run; Go's own caches stay where they are.
GOPATH=$(go env GOPATH) GOCACHE=$(go env GOCACHE) GOMODCACHE=$(go env GOMODCACHE)
export GOPATH GOCACHE GOMODCACHE
cache=$work/cache
mkdir -p "$cache"
if [ "$(go env GOOS)" = windows ]; then
    LOCALAPPDATA=$(cd "$cache" && pwd -W)
    export LOCALAPPDATA
else
    export HOME="$cache" XDG_CACHE_HOME="$cache/.cache"
fi
for cgo in 0 1; do
    # With cgo only where a C compiler is at hand, and not on Windows: the gcc on an Arm64 runner
    # compiles for x64.
    if [ "$cgo" = 1 ] && { [ "$(go env GOOS)" = windows ] || ! command -v "$(go env CC)" >/dev/null 2>&1; }; then
        continue
    fi
    env -u HTM_LIBRARY_PATH CGO_ENABLED=$cgo go run .
done
# Without the embedded libraries, as htm_noembed builds it.
CGO_ENABLED=0 go vet -tags htm_noembed .
find "$cache" \( -name 'libhtm*' -o -name htm.dll \) | grep . >/dev/null || { echo "no library extracted under $cache"; exit 1; }
