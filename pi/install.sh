#!/bin/bash
# Installs HAloha on a Raspberry Pi, a PC or another device with Debian without a desktop,
# and starts it at every boot. Run it again to update the program.
#
#   sudo ./install.sh              install or update
#   sudo ./install.sh --uninstall  remove everything but the settings
#
# The files haloha and haloha.service have to be next to this script. A
# config.toml and ha_token next to it are used too, otherwise it asks.
set -euo pipefail

SETTINGS=/etc/haloha
PROGRAM=/usr/local/bin/haloha
SERVICE=/etc/systemd/system/haloha.service

fail() {
    echo "Error: $*" >&2
    exit 1
}

[ "$(id -u)" = 0 ] || fail "run it with sudo"

case "${1:-}" in
"") ;;
--uninstall)
    systemctl disable --now haloha.service 2>/dev/null || true
    rm -f "$PROGRAM" "$SERVICE" "$SERVICE.d/framebuffer.conf"
    rmdir "$SERVICE.d" 2>/dev/null || true
    rm -rf /var/cache/haloha
    systemctl daemon-reload
    if id haloha >/dev/null 2>&1; then userdel haloha; fi
    systemctl start getty@tty1.service || true
    echo "HAloha is removed. Its settings and token are still in $SETTINGS."
    echo "seatd and the other packages stay installed."
    exit 0
    ;;
*) fail "unknown option $1" ;;
esac

cd "$(dirname "$(readlink -f "$0")")"
[ -f haloha ] && [ -f haloha.service ] || fail "haloha and haloha.service have to be next to this script"
command -v apt-get >/dev/null || fail "this script needs Debian or Raspberry Pi OS"
system=$(dpkg --print-architecture)
case "$system" in
arm64 | armhf | amd64) ;;
*) fail "there is no package for this kind of system ($system)" ;;
esac
# This byte of a program tells for which kind of processor it is.
processor=$(od -An -tu1 -j18 -N1 haloha | tr -d ' ')
case "$system $processor" in
"arm64 183" | "armhf 40" | "amd64 62") ;;
*) fail "this package is for another system. Take the one that ends in linux-$system.tar.gz" ;;
esac

# Only one program can use the screen. Turning off a desktop is up to the user.
if [ "$(systemctl get-default)" = graphical.target ] && systemctl cat display-manager.service >/dev/null 2>&1; then
    cat >&2 <<'TEXT'
A desktop is installed and starts at boot, but HAloha needs the screen for itself.
To start without the desktop from now on:

    sudo systemctl set-default multi-user.target
    sudo reboot

Then run this script again. To get the desktop back later:

    sudo ./install.sh --uninstall
    sudo systemctl set-default graphical.target
    sudo reboot
TEXT
    exit 1
fi

echo "Installing packages ..."
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq \
    seatd libinput10 libxkbcommon0 libseat1 libfontconfig1 ca-certificates >/dev/null
chmod +x haloha
./haloha --help >/dev/null || fail "the program does not run here. It needs Raspberry Pi OS or Debian 12 (Bookworm) or newer"
systemctl enable --quiet --now seatd.service

id haloha >/dev/null 2>&1 || useradd --system --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin haloha
# seatd gives access to the screen and the touchscreen to one of these groups.
for group in video render input; do
    if getent group "$group" >/dev/null; then usermod -aG "$group" haloha; fi
done

# The token is only for the program, and never readable for others.
install -d -m 750 -o root -g haloha "$SETTINGS"
if [ ! -e "$SETTINGS/config.toml" ]; then
    if [ -f config.toml ]; then
        install -m 640 -o root -g haloha config.toml "$SETTINGS/config.toml"
    else
        read -rp "Address of Home Assistant [http://homeassistant.local:8123]: " url
        url=${url:-http://homeassistant.local:8123}
        [[ $url =~ ^https?://[^\"\\[:space:]]+$ ]] || fail "the address has to start with http:// or https://"
        language=en
        system=$(sed -n 's/^LANG="\?\([A-Za-z_]*\).*/\1/p' /etc/default/locale 2>/dev/null | head -n 1 || true)
        case "$system" in
        pt_BR | zh_*) language=${system/_/-} ;;
        en* | C | POSIX) ;;
        [a-z][a-z]_*) language=${system%%_*} ;;
        esac
        install -m 640 -o root -g haloha /dev/stdin "$SETTINGS/config.toml" <<TEXT
# All settings are explained in config.example.toml.
# After a change: sudo systemctl restart haloha

[home_assistant]
url = "$url"
token_file = "ha_token"

[display]
language = "$language"
theme = "dark"
# dashboard = "wall-tablet"
TEXT
    fi
fi
if [ ! -e "$SETTINGS/ha_token" ] && grep -q '^ *token_file *= *"ha_token"' "$SETTINGS/config.toml"; then
    if [ -f ha_token ]; then
        install -m 640 -o root -g haloha ha_token "$SETTINGS/ha_token"
    else
        echo "Create a long-lived access token in Home Assistant: your profile > Security."
        read -rsp "Paste it here (it is not shown): " token
        echo
        [ -n "$token" ] || fail "no token given"
        install -m 640 -o root -g haloha /dev/stdin "$SETTINGS/ha_token" <<<"$token"
    fi
fi

# The program has letters for most languages. The others need a font of the system.
language=$(sed -n 's/^ *language *= *"\([^"]*\)".*/\1/p' "$SETTINGS/config.toml" | head -n 1)
fonts=
case "$language" in
ja* | ko* | zh*) fonts=fonts-noto-cjk ;;
ar* | bn* | fa* | he* | hi* | hy* | ka* | ml* | ta* | te* | th* | ur*) fonts=fonts-noto-core ;;
esac
if [ -n "$fonts" ] && [ "$(dpkg-query -W -f='${db:Status-Status}' "$fonts" 2>/dev/null)" != installed ]; then
    echo "Installing the font for the language $language ..."
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends "$fonts" >/dev/null
fi

# After an uninstall, the group can have another number.
for file in config.toml ha_token; do
    if [ -e "$SETTINGS/$file" ]; then chown root:haloha "$SETTINGS/$file"; fi
done

install -m 755 haloha "$PROGRAM"
install -m 644 haloha.service "$SERVICE"
# The processor of the Raspberry Pi 1 and Zero is faster with the simple way to the screen.
if [ "$(uname -m)" = armv6l ] && [ -e /dev/fb0 ] && [ ! -e "$SERVICE.d/framebuffer.conf" ]; then
    install -d -m 755 "$SERVICE.d"
    install -m 644 /dev/stdin "$SERVICE.d/framebuffer.conf" <<'TEXT'
[Service]
Environment=SLINT_BACKEND_LINUXFB=1
TEXT
fi
systemctl daemon-reload
systemctl enable --quiet haloha.service
systemctl restart haloha.service

# If it cannot use the screen, it ends at once and starts again as another process.
first=$(systemctl show -P MainPID haloha.service)
sleep 5
if [ "$first" != 0 ] && [ "$(systemctl show -P MainPID haloha.service)" = "$first" ]; then
    echo "Aloha! HAloha is running and starts at every boot."
else
    echo "HAloha is installed, but does not stay running. Its last messages:" >&2
    journalctl -u haloha.service -n 10 --no-pager -o cat >&2
    exit 1
fi
