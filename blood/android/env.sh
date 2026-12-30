# Where Android's tools and Java are, and which version this is, for the scripts here: `. ./env.sh`.
# The NDK is always the one that `mise run setup:android` installs, whatever a shell says: GitHub's runners bring an older one.
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk} JAVA_TOOL_OPTIONS=
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/28.2.13676358
tools=$ANDROID_HOME/build-tools/36.0.0 jar=$ANDROID_HOME/platforms/android-36/android.jar
llvm=$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin cache=${XDG_CACHE_HOME:-$HOME/.cache}/hyvel
# For Robolectric: Android itself is where `jars.sh` put it.
offline="-Drobolectric.offline=true -Drobolectric.dependency.dir=$cache/jars"
# The Java of mise.toml: jlink from 27 on refuses Android's java.base.
JAVA_HOME=$(mise where java); export JAVA_HOME PATH=$JAVA_HOME/bin:$PATH
# The release script reads the version from the same place.
manifest=$(dirname "${BASH_SOURCE[0]}")/AndroidManifest.xml
build=$(sed -n 's/^<manifest .*android:versionCode="\([0-9]*\)".*/\1/p' "$manifest") version=$(sed -n 's/^<manifest .*android:versionName="\([^"]*\)".*/\1/p' "$manifest")
[[ $build && $version ]] || { echo "no version in $manifest" >&2; exit 1; }

cached() (
    local dir=$1 make=$2 work
    shift 2
    mkdir -p "${dir%/*}"
    exec 9>"$dir.lock"; flock 9
    if [ -f "$dir/.sums" ] && (cd "$dir" && sha256sum * | cmp -s .sums -); then exit 0; fi
    work=$(mktemp -d "$dir.XXXXXXXX"); trap 'rm -rf "$work"' EXIT
    "$make" "$work" "$@"
    (cd "$work" && sha256sum * > .sums)
    rm -rf "${dir:?}"; mv -T "$work" "$dir"
)
