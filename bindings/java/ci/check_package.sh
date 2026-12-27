#!/bin/sh
# Tests the package against one platform's native library (HTM_JNI_LIBRARY_PATH), then runs a
# program that installs the JAR from a local Maven repository, without the library path, so it
# loads the library from the JAR.
#
# Usage, in bindings/java: ci/check_package.sh PLATFORM LIBRARY [PACKAGE]
#   PLATFORM  the platform folder, such as linux-musl-x86_64
#   LIBRARY   the htmjni library for it
#   PACKAGE   a folder holding the package as published (the JAR with every platform's library,
#             and pom.xml); without it, the JAR is packed here with LIBRARY only
set -eu

platform=$1
library=$2
# On Windows (Git Bash), the Windows form of the paths, for Java.
here=$(pwd -W 2>/dev/null || pwd)
absolute() {
    case $1 in
        /* | [A-Za-z]:*) printf '%s' "$1" ;;
        *) printf '%s' "$here/$1" ;;
    esac
}
library=$(absolute "$library")
case $(uname -s) in
    MINGW* | MSYS* | CYGWIN*)
        # Without unzip, as in Git for Windows, mvnw downloads Maven's .tar.gz, and the checksum
        # in maven-wrapper.properties is the .zip's; mvnw.cmd always takes the .zip.
        mvnw="cmd //c mvnw.cmd"
        home=$(cygpath -m "$HOME")
        ;;
    *)
        mvnw=./mvnw
        home=$HOME
        ;;
esac

# shellcheck disable=SC2086
HTM_JNI_LIBRARY_PATH=$library $mvnw -B verify

work=$(mktemp -d "$here/target/package-check.XXXXXX")
# A new local repository, so the JAR installed now is the one used; plugins and other
# artifacts still come from the usual one.
repository="-Dmaven.repo.local=$work/repository -Dmaven.repo.local.tail=${MAVEN_REPOSITORY:-$home/.m2/repository}"
if [ $# -ge 3 ]; then
    package=$(absolute "$3")
    jar=$package/html-to-markdown-converter-0.1.0.jar
    sources_jar=$package/html-to-markdown-converter-0.1.0-sources.jar
    # shellcheck disable=SC2086
    $mvnw -B install:install-file "-Dfile=$jar" "-DpomFile=$package/pom.xml" $repository
else
    mkdir -p "$work/native/$platform"
    cp "$library" "$work/native/$platform/"
    ci/hash_natives.sh "$work/native"
    # Tested above; packed again with the library and installed.
    # shellcheck disable=SC2086
    $mvnw -B install -DskipTests "-Dhtm.native.dir=$work/native" $repository
    jar=target/html-to-markdown-converter-0.1.0.jar
    sources_jar=target/html-to-markdown-converter-0.1.0-sources.jar
fi

bin=${JAVA_HOME:+$JAVA_HOME/bin/}
# The sources JAR holds sources, not the libraries.
sources=$("${bin}jar" tf "$sources_jar")
if printf '%s\n' "$sources" | grep native/; then
    echo "the sources JAR holds native files"
    exit 1
fi

# The library and its hash are in the JAR.
"${bin}jar" tf "$jar" | grep -q "com/oxylabs/htmltomarkdown/native/$platform/.*\.sha256"

# shellcheck disable=SC2086
env -u HTM_JNI_LIBRARY_PATH $mvnw -B -q -f ci/smoke/pom.xml compile exec:java $repository \
    "-Dhtm.jni.cache.dir=$work/cache" "-Dsmoke.repository=$work/repository"

# As a named module on the module path, linked into a runtime image by jlink, which takes only
# named modules: a module that requires the package converts with the JAR's library.
case $(uname -s) in
    MINGW* | MSYS* | CYGWIN*) separator=';' ;;
    *) separator=':' ;;
esac
module=$work/module
mkdir -p "$module/src/check"
printf 'module check {\n    requires com.oxylabs.htmltomarkdown;\n}\n' > "$module/src/module-info.java"
cat > "$module/src/check/Main.java" <<'JAVA'
package check;

public final class Main {
    public static void main(String[] args) {
        System.out.print(com.oxylabs.htmltomarkdown.HtmlToMarkdown.convert("<p>Module</p>").markdown());
    }
}
JAVA
"${bin}javac" --module-path "$jar" -d "$module/classes" "$module/src/module-info.java" "$module/src/check/Main.java"
"${bin}jlink" --module-path "$jar$separator$module/classes" --add-modules check --output "$module/image"
output=$("$module/image/bin/java" --enable-native-access=com.oxylabs.htmltomarkdown "-Dhtm.jni.cache.dir=$work/module-cache" -m check/check.Main)
if [ "$output" != "Module" ]; then
    echo "the module printed: $output"
    exit 1
fi
