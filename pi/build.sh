#!/bin/bash
# Builds the package for a Raspberry Pi with a 64-bit system, on any computer
# with Docker. It is quick on ARM, such as a Mac with an Apple chip, and very
# slow elsewhere. The result is in the folder build.
#
#   pi/build.sh
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name=haloha-$version-linux-arm64
mkdir -p build

# Bookworm is the oldest system that is supported. Newer ones can run it too.
# The two volumes keep the downloads and parts for the next time.
docker run --rm -i --platform linux/arm64 \
    -v "$PWD:/src:ro" -v "$PWD/build:/out" \
    -v haloha-cargo:/usr/local/cargo/registry -v haloha-target:/target \
    -w /src -e CARGO_TARGET_DIR=/target -e NAME="$name" -e OWNER="$(id -u):$(id -g)" \
    rust:bookworm bash -s <<'INSIDE'
set -euo pipefail
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq cmake clang pkg-config \
    libinput-dev libudev-dev libxkbcommon-dev libseat-dev libfontconfig-dev >/dev/null
cargo build --release --locked --no-default-features --features kiosk

# It has to start and draw before anyone gets it.
/target/release/haloha --demo --screenshot /tmp/demo.png
test -s /tmp/demo.png

rm -rf "/out/$NAME" "/out/$NAME.tar.gz" "/out/$NAME.tar.gz.sha256"
mkdir "/out/$NAME"
cp /target/release/haloha pi/install.sh pi/haloha.service config.example.toml \
    README.md CHANGELOG.md NOTICE.md LICENSE* "/out/$NAME/"
tar -C /out --owner=0 --group=0 --numeric-owner -czf "/out/$NAME.tar.gz" "$NAME"
(cd /out && sha256sum "$NAME.tar.gz" >"$NAME.tar.gz.sha256")
chown -R "$OWNER" "/out/$NAME" "/out/$NAME.tar.gz" "/out/$NAME.tar.gz.sha256"
INSIDE

echo "Done: build/$name.tar.gz"
