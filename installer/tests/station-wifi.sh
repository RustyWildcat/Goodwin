#!/bin/sh
set -eu
script=$(cd "$(dirname "$0")/.." && pwd)/station-wifi.sh
workdir=$(mktemp -d)
trap 'rm -rf "$workdir"' EXIT
config_file="$workdir/wpa_supplicant.conf"
# Simulate cmdline discovery and wpa_cli. All file operations use the fixture.
pidof() { echo "$$"; }
tr() { printf '%s\n' wpa_supplicant -i wlan0 -c "$config_file"; }
wpa_cli() {
    echo called >> "$workdir/reloads"
    if [ -f "$workdir/firmware-copy" ]; then cp "$workdir/firmware-copy" "$config_file"; fi
    echo OK
}
sync() {
    cksum < "$config_file" >> "$workdir/syncs"
    [ ! -f "$workdir/sync-error" ]
}
run() (mode=$1; transport=$2; . "$script")
cat > "$config_file" <<'EOF'
ctrl_interface=/var/run/wpa_supplicant
network={
    ssid=" Home#1 "
    psk="original secret"
    priority=50
    disabled=1
}
network={
    ssid=76697369746f72
    key_mgmt=NONE
}
network={
    ssid="work"
    key_mgmt=WPA-EAP
    password="enterprise secret"
}
EOF
initial=$(run scan usb)
printf '%s\n' "$initial" | grep -q '^GOODWIN_WIFI LIST writable '
printf '%s\n' "$initial" | grep -q '50.psk." Home#1 "'
printf '%s\n' "$initial" | grep -q '0.other."work"'
if printf '%s' "$initial" | grep -q secret; then exit 1; fi
revision=$(printf '%s\n' "$initial" | awk 'END {print $NF}')
apply() { printf '%s\n' "$revision" "$@" END | run save "$transport_kind"; }
transport_kind=network
original_sum=$(cksum < "$config_file")
saved=$(apply '1 8 - -' '0 7 - -' 'new 3 6e6577 open')
[ "$(head -1 "$workdir/syncs")" = "$original_sum" ]
[ "$(tail -1 "$workdir/syncs")" = "$(cksum < "$config_file")" ]
[ ! -e "$workdir/reloads" ]
grep -q 'psk="original secret"' "$config_file"
grep -q 'password="enterprise secret"' "$config_file"
grep -q 'disabled=1' "$config_file"
next=$(run scan usb)
[ "$saved" = "GOODWIN_WIFI SAVED ${next##* }" ]
printf '%s\n' "$next" | grep -q '7.psk." Home#1 "'
printf '%s\n' "$next" | grep -q '3.open.6e6577'
cp "$config_file" "$workdir/saved"
[ "$(apply '1 99 - -')" = 'GOODWIN_WIFI STALE' ]
cmp "$workdir/saved" "$config_file"
revision=$(printf '%s\n' "$next" | awk 'END {print $NF}')
transport_kind=usb
[ "$(printf '%s\n' "$revision" '1 99 - -' | run save usb)" = 'GOODWIN_WIFI WRITE_FAILED' ]
cmp "$workdir/saved" "$config_file"
saved=$(apply '0 - 74657374 open')
next=$(run scan usb)
[ "$saved" = "GOODWIN_WIFI RELOADED ${next##* }" ]
grep -q called "$workdir/reloads"
if grep -q 'original secret' "$config_file"; then exit 1; fi
grep -q 'ssid=74657374' "$config_file"
revision=${next##* }
touch "$workdir/sync-error"
[ "$(apply '0 25 - -')" = 'GOODWIN_WIFI WRITE_FAILED' ]
[ "$(run scan usb)" = "$next" ]
rm "$workdir/sync-error"
cp "$config_file" "$workdir/firmware-copy"
[ "$(apply '0 25 - -')" = 'GOODWIN_WIFI UNCONFIRMED' ]
printf 'Wi-Fi discovery, edit, reorder, persistence checks and USB reload: OK\n'
