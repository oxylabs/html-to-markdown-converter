#!/bin/sh
# Checks the gem for one platform with its C library:
#
#   ci/check_gem.sh PLATFORM LIBRARY
#
# Runs the tests against LIBRARY, builds the platform gem into pkg/, installs it into a new
# GEM_HOME under tmp/, and runs ci/smoke.rb there without HTM_LIBRARY_PATH.
set -eu

if [ "$#" -ne 2 ]; then
    echo "usage: ci/check_gem.sh PLATFORM LIBRARY" >&2
    exit 2
fi
platform=$1
library=$2
# On Windows (Git Bash), the Windows form of a path, for Ruby.
case $library in
    /* | [A-Za-z]:*) ;;
    *) library=$({ pwd -W 2>/dev/null || pwd; })/$library ;;
esac
root=$(cd "$(dirname "$0")/.." && { pwd -W 2>/dev/null || pwd; })

HTM_LIBRARY_PATH=$library ruby -S rake -f "$root/Rakefile" test

gem_file=$(ruby "$root/ci/build_gem.rb" "$platform" "$library")

work=$root/tmp/check-$platform
rm -rf "$work"
mkdir -p "$work/run"
gem_home=$work/gems
# The installed gem, then Ruby's own gems (Fiddle is one from Ruby 4.0).
gem_path=$(ruby -e 'print [ARGV[0], Gem.default_dir].join(File::PATH_SEPARATOR)' "$gem_home")
GEM_HOME=$gem_home GEM_PATH=$gem_path ruby -S gem install --local --no-document "$gem_file"

cd "$work/run"
unset HTM_LIBRARY_PATH RUBYLIB RUBYOPT
GEM_HOME=$gem_home GEM_PATH=$gem_path ruby -w "$root/ci/smoke.rb"
