#!/bin/bash
# Builds the app for Android, on a computer with Rust, CMake, Java, Python, Git and the
# Android SDK with its NDK. The result is in the folder build.
#
#   android/build.sh                      for 64-bit and 32-bit ARM devices
#   android/build.sh aarch64-linux-android   only for this one
#
# Android only updates an app that has the same key. KEYSTORE and KEYSTORE_PASSWORD
# name the file with it. Without them, the app gets the test key of this computer.
set -euo pipefail
cd "$(dirname "$0")/.."

fail() {
    echo "Error: $*" >&2
    exit 1
}

# Android 8 is the oldest system it is for, and 15 the newest whose rules it follows.
oldest=26
newest=34

export ANDROID_HOME=${ANDROID_HOME:-$HOME/Library/Android/sdk}
[ -d "$ANDROID_HOME" ] || fail "set ANDROID_HOME to the folder of the Android SDK"
studio="/Applications/Android Studio.app/Contents/jbr/Contents/Home"
if [ -z "${JAVA_HOME:-}" ] && [ -d "$studio" ]; then export JAVA_HOME=$studio; fi
[ -n "${JAVA_HOME:-}" ] || fail "set JAVA_HOME to the folder of Java"
export PATH=$JAVA_HOME/bin:$PATH
last() { find "$1" -mindepth 1 -maxdepth 1 -type d -name "$2" | sort -V | tail -n 1; }
export ANDROID_NDK_ROOT=${ANDROID_NDK_ROOT:-$(last "$ANDROID_HOME/ndk" '[0-9]*')}
kit=$(sed -n 's/^Pkg.Revision *= *\([0-9]*\).*/\1/p' "$ANDROID_NDK_ROOT/source.properties" 2>/dev/null || true)
# The graphics library of Slint comes ready-made, and needs this one.
[ "${kit:-0}" -ge 30 ] || fail "install version 30 or newer of the NDK, in Android Studio or with sdkmanager"
export ANDROID_NDK_HOME=$ANDROID_NDK_ROOT ANDROID_NDK=$ANDROID_NDK_ROOT
tools=$(last "$ANDROID_HOME/build-tools" '[0-9]*')
platform=$(last "$ANDROID_HOME/platforms" 'android-[0-9]*')/android.jar
compilers=$(last "$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt" '*')/bin

# For 32-bit devices, the graphics library has to be built, with this tool.
ninja=$(find "$ANDROID_HOME/cmake" -type f -name ninja 2>/dev/null | sort -V | tail -n 1)
if [ -n "$ninja" ]; then export PATH=$PATH:$(dirname "$ninja"); fi

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
grep -qx "version = \"$version\"" android/Cargo.toml || fail "android/Cargo.toml has another version"
IFS=. read -r major minor patch <<<"$version"
name=haloha-$version-android
folder=${CARGO_TARGET_DIR:-target}
work=$folder/apk
rm -rf "$work"
mkdir -p "$work" build

targets=("$@")
[ $# -gt 0 ] || targets=(aarch64-linux-android armv7-linux-androideabi)
for target in "${targets[@]}"; do
    case "$target" in
    aarch64-linux-android) abi=arm64-v8a clang=aarch64-linux-android ;;
    armv7-linux-androideabi) abi=armeabi-v7a clang=armv7a-linux-androideabi ;;
    x86_64-linux-android) abi=x86_64 clang=x86_64-linux-android ;;
    *) fail "unknown kind of device $target" ;;
    esac
    rustup target add "$target"
    lower=${target//-/_}
    upper=$(tr '[:lower:]' '[:upper:]' <<<"$lower")
    export "CC_$lower=$compilers/$clang$oldest-clang" "CXX_$lower=$compilers/$clang$oldest-clang++" "AR_$lower=$compilers/llvm-ar"
    export "CARGO_TARGET_${upper}_LINKER=$compilers/$clang$oldest-clang"
    # Newer devices have larger pages of memory. The other option finds missing parts
    # here, and not only when the app starts.
    export "CARGO_TARGET_${upper}_RUSTFLAGS=-C link-arg=-Wl,-z,max-page-size=16384 -C link-arg=-Wl,-z,defs"
    cargo build --release --locked --package haloha-android --target "$target"
    mkdir -p "$work/lib/$abi"
    cp "$folder/$target/release/libhaloha_android.so" "$work/lib/$abi/"
done

"$tools/aapt2" compile --dir android/res -o "$work/res.zip"
"$tools/aapt2" link -o "$work/first.apk" -I "$platform" --manifest android/AndroidManifest.xml \
    --min-sdk-version $oldest --target-sdk-version $newest \
    --version-name "$version" --version-code $((major * 10000 + minor * 100 + patch)) "$work/res.zip"
mkdir -p "$work/assets"
cp NOTICE.md LICENSE* "$work/assets/"
# The system loads the program from the package itself, so it must not be compressed.
(cd "$work" && zip -q -r first.apk assets && zip -q -0 -r first.apk lib)
"$tools/zipalign" -f -P 16 4 "$work/first.apk" "$work/aligned.apk"

if [ -n "${KEYSTORE:-}" ]; then
    : "${KEYSTORE_PASSWORD:?}"
else
    KEYSTORE=$HOME/.android/debug.keystore
    export KEYSTORE_PASSWORD=android
    name=$name-test
    [ -f "$KEYSTORE" ] || fail "there is no test key yet. Android Studio creates it with the first app"
fi
"$tools/apksigner" sign --ks "$KEYSTORE" --ks-pass env:KEYSTORE_PASSWORD --out "build/$name.apk" "$work/aligned.apk"
"$tools/apksigner" verify --min-sdk-version $oldest "build/$name.apk"
rm -f "build/$name.apk.idsig"
(cd build && shasum -a 256 "$name.apk" >"$name.apk.sha256")
echo "Done: build/$name.apk"
