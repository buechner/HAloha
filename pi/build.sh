#!/bin/bash
# Builds a package for a Raspberry Pi or a similar device, on any computer with
# Docker. The results are in the folder build.
#
#   pi/build.sh          for 64-bit systems. It is quick on ARM, such as a Mac
#                        with an Apple chip, and very slow elsewhere.
#   pi/build.sh armhf    for 32-bit systems, from the Raspberry Pi 1 and Zero on
#   pi/build.sh amd64    for PCs with an Intel or AMD processor. It is quick on
#                        such a PC, and slower elsewhere.
set -euo pipefail
cd "$(dirname "$0")/.."

arch=${1:-arm64}
parts=haloha-target
case "$arch" in
arm64) platform=(--platform linux/arm64) ;;
# Its parts would have the same names as those for arm64.
amd64) platform=(--platform linux/amd64) parts=haloha-target-amd64 ;;
# This one is translated from any kind of computer, which is quick everywhere.
# Without a platform, Docker would take the image of the last build for a PC.
armhf) platform=(--platform "linux/$(docker version --format '{{.Server.Arch}}')") ;;
*)
    echo "Usage: pi/build.sh [arm64|armhf|amd64]" >&2
    exit 1
    ;;
esac
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
name=haloha-$version-linux-$arch
mkdir -p build

# Bookworm is the oldest system that is supported. Newer ones can run it too.
# The two volumes keep the downloads and parts for the next time.
docker run --rm -i "${platform[@]}" \
    -v "$PWD:/src:ro" -v "$PWD/build:/out" \
    -v haloha-cargo:/usr/local/cargo/registry -v "$parts:/target" \
    -w /src -e CARGO_TARGET_DIR=/target -e NAME="$name" -e ARCH="$arch" -e OWNER="$(id -u):$(id -g)" \
    rust:bookworm bash -s <<'INSIDE'
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
libraries=(libinput-dev libudev-dev libxkbcommon-dev libseat-dev libfontconfig-dev)
apt-get update -qq

if [ "$ARCH" != armhf ]; then
    apt-get install -y -qq cmake clang pkg-config "${libraries[@]}" >/dev/null
    cargo build --release --locked --no-default-features --features kiosk
    program=/target/release/haloha
    run=("$program")
else
    # The libraries of Raspberry Pi OS (Raspbian) run on every Raspberry Pi. Those
    # of Debian need at least an ARMv7 processor, which the first ones do not have.
    apt-get install -y -qq cmake clang lld pkg-config mmdebstrap gpg qemu-user >/dev/null
    curl -fsS https://archive.raspbian.org/raspbian.public.key | gpg --dearmor >/tmp/raspbian.gpg
    keys=$(gpg --show-keys --with-colons /tmp/raspbian.gpg | awk -F: '$1 == "pub" {n++; next} $1 == "fpr" && !f {f = $10} END {print n, f}')
    if [ "$keys" != "1 A0DA38D0D76E8B5D638872819165938D90FDDD2E" ]; then
        echo "Error: this is not the key of Raspbian: $keys" >&2
        exit 1
    fi
    system=/tmp/raspbian
    include=$(IFS=,; echo "libc6-dev,libgcc-12-dev,libstdc++-12-dev,${libraries[*]}")
    mmdebstrap --quiet --variant=extract --architectures=armhf --keyring=/tmp/raspbian.gpg \
        --include="$include" bookworm "$system" http://raspbian.raspberrypi.com/raspbian

    target=arm-unknown-linux-gnueabihf
    rustup target add "$target"
    # ARMv6 with VFPv2, the processor of the Raspberry Pi 1 and Zero.
    flags="--target=arm-linux-gnueabihf --sysroot=$system -marm -march=armv6k+fp -mfpu=vfp -mfloat-abi=hard"
    export CC_arm_unknown_linux_gnueabihf=clang CXX_arm_unknown_linux_gnueabihf=clang++ AR_arm_unknown_linux_gnueabihf=llvm-ar
    export CFLAGS_arm_unknown_linux_gnueabihf=$flags CXXFLAGS_arm_unknown_linux_gnueabihf=$flags
    export BINDGEN_EXTRA_CLANG_ARGS_arm_unknown_linux_gnueabihf="--sysroot=$system"
    export CARGO_TARGET_ARM_UNKNOWN_LINUX_GNUEABIHF_LINKER=clang
    export CARGO_TARGET_ARM_UNKNOWN_LINUX_GNUEABIHF_RUSTFLAGS="-C target-cpu=arm1176jzf-s -C link-arg=--target=arm-linux-gnueabihf -C link-arg=--sysroot=$system -C link-arg=-fuse-ld=lld"
    export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_SYSROOT_DIR=$system
    export PKG_CONFIG_LIBDIR=$system/usr/lib/arm-linux-gnueabihf/pkgconfig:$system/usr/share/pkgconfig
    # The assembler code of this library for ARM needs a newer processor.
    export AWS_LC_SYS_NO_ASM=1
    cargo build --release --locked --no-default-features --features kiosk --target "$target"
    program=/target/$target/release/haloha
    readelf -A "$program" | grep -E 'Tag_(CPU_arch|FP_arch):'
    readelf -A "$program" | grep -qx '  Tag_CPU_arch: v6[A-Z0-9]*'
    # The emulated processor is that of a Raspberry Pi 1, and fails at newer commands.
    # The two settings are those with which the program would start itself again.
    run=(env MALLOC_MMAP_THRESHOLD_=131072 MALLOC_ARENA_MAX=2 qemu-arm -cpu arm1176 -L "$system"
        -E "LD_LIBRARY_PATH=$system/lib/arm-linux-gnueabihf:$system/usr/lib/arm-linux-gnueabihf" "$program")
fi

# It has to start and draw before anyone gets it.
"${run[@]}" --demo --screenshot /tmp/demo.png
test -s /tmp/demo.png

rm -rf "/out/$NAME" "/out/$NAME.tar.gz" "/out/$NAME.tar.gz.sha256"
mkdir "/out/$NAME"
cp "$program" pi/install.sh pi/haloha.service config.example.toml \
    README.md CHANGELOG.md NOTICE.md LICENSE* "/out/$NAME/"
tar -C /out --owner=0 --group=0 --numeric-owner -czf "/out/$NAME.tar.gz" "$NAME"
(cd /out && sha256sum "$NAME.tar.gz" >"$NAME.tar.gz.sha256")
chown -R "$OWNER" "/out/$NAME" "/out/$NAME.tar.gz" "/out/$NAME.tar.gz.sha256"
INSIDE

echo "Done: build/$name.tar.gz"
