#!/bin/bash
# Builds a package for the Mac, on a Mac with Rust, CMake and the command line
# tools of Xcode. One program runs on Macs with Apple and with Intel processors.
# The result is in the folder build.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name=haloha-$version-macos
targets=(aarch64-apple-darwin x86_64-apple-darwin)
folder=${CARGO_TARGET_DIR:-target}
export MACOSX_DEPLOYMENT_TARGET=11.0

rustup target add "${targets[@]}"
programs=()
for target in "${targets[@]}"; do
    cargo build --release --locked --target "$target"
    programs+=("$folder/$target/release/haloha")
done

rm -rf "build/$name" "build/$name.tar.gz" "build/$name.tar.gz.sha256"
mkdir -p "build/$name"
lipo -create -output "build/$name/haloha" "${programs[@]}"
# A signature without a name. Without any, Macs with Apple processors refuse to start it.
codesign --force --sign - "build/$name/haloha"
codesign --verify --strict "build/$name/haloha"
kinds=" $(lipo -archs "build/$name/haloha") "
[[ $kinds == *" arm64 "* && $kinds == *" x86_64 "* ]] || { echo "Error: only for$kinds" >&2; exit 1; }

# It has to start and draw before anyone gets it.
picture=$(mktemp -d)/demo.png
"build/$name/haloha" --demo --screenshot "$picture"
test -s "$picture"
rm -r "$(dirname "$picture")"

cp config.example.toml README.md CHANGELOG.md NOTICE.md LICENSE* "build/$name/"
# Without the additional files that macOS would write for its own attributes.
COPYFILE_DISABLE=1 tar -C build --no-xattrs --uid 0 --gid 0 -czf "build/$name.tar.gz" "$name"
(cd build && shasum -a 256 "$name.tar.gz" >"$name.tar.gz.sha256")

echo "Done: build/$name.tar.gz"
