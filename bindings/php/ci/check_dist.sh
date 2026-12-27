#!/bin/sh
# Installs the package from a distribution tree (made by ci/dist.php) into a new project with
# Composer, and runs ci/smoke.php there without HTM_LIBRARY_PATH: once with FFI::cdef, and once
# through preload.php if OPcache is available.
#
# Usage, in bindings/php: ci/check_dist.sh DIST
#   DIST  the distribution tree; it must hold the library for this platform
# COMPOSER_COMMAND may name the Composer command (default: composer).
set -eu

# On Windows (Git Bash), the Windows form of the path, for Composer.
dist=$(cd "$1" && { pwd -W 2>/dev/null || pwd; })
ci=$(cd "$(dirname "$0")" && pwd)
composer=${COMPOSER_COMMAND:-composer}

project=$(mktemp -d "${TMPDIR:-/tmp}/htm-php-check.XXXXXX")
trap 'rm -rf "$project"' EXIT
cat > "$project/composer.json" <<EOF
{
    "repositories": [
        {"type": "path", "url": "$dist", "options": {"symlink": false, "versions": {"oxylabs/html-to-markdown-converter": "0.1.0"}}}
    ],
    "require": {
        "oxylabs/html-to-markdown-converter": "0.1.0"
    }
}
EOF

cd "$project"
unset HTM_LIBRARY_PATH
$composer install --no-interaction --no-progress
test -d vendor/oxylabs/html-to-markdown-converter/lib
test ! -L vendor/oxylabs/html-to-markdown-converter

# Not piped: the exit status is php's.
php "$ci/smoke.php" > smoke.out
cat smoke.out
grep -qx 'ok cdef' smoke.out

# PHP has no preloading on Windows.
if php -r 'exit(PHP_OS_FAMILY !== "Windows" && function_exists("opcache_get_status") ? 0 : 1);'; then
    php -d opcache.enable_cli=1 \
        -d "opcache.preload=$project/vendor/oxylabs/html-to-markdown-converter/preload.php" \
        -d ffi.enable=preload "$ci/smoke.php" > smoke.out
    cat smoke.out
    grep -qx 'ok preload' smoke.out
else
    echo "check_dist.sh: no preloading here (Windows, or no OPcache); the preload path was not checked"
fi
echo "check_dist.sh: passed"
