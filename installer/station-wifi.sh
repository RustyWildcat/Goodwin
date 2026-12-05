# The caller prepends mode=scan or mode=save and transport=usb or network.
# Keep supplicant credentials on the Station. Only emit profile metadata.
exec 2>/dev/null
umask 077
fail() { echo "GOODWIN_WIFI $1"; exit 0; }
config=
choose() {
    path=$(readlink -f "$1") && [ -f "$path" ] || return 0
    [ -z "$config" ] || [ "$config" = "$path" ] || fail AMBIGUOUS
    config=$path
}
pids=$(pidof wpa_supplicant)
for pid in $pids; do
    # Accept both "-c/path" and "-c /path", including per-interface -N groups.
    paths=$(tr '\000' '\n' < "/proc/$pid/cmdline" | awk '
        function emit() { if (cfg != "" && (iface == "" || iface == "wlan0")) print cfg }
        $0 == "-N" { emit(); cfg=""; iface=""; next }
        /^-c/ { cfg=substr($0,3); if (cfg == "") {getline; cfg=$0}; next }
        /^-i/ { iface=substr($0,3); if (iface == "") {getline; iface=$0}; next }
        END {emit()}')
    while IFS= read -r candidate; do
        case "$candidate" in /*) choose "$candidate";; esac
    done <<EOF
$paths
EOF
done
if [ -z "$config" ] && [ -z "$pids" ]; then
    for candidate in /data/wpa_supplicant.conf /bkupgrade/data/wpa_supplicant.conf; do
        choose "$candidate"
    done
fi
[ -n "$config" ] && [ -r "$config" ] || fail UNAVAILABLE
dir=$(dirname "$config")
revision() {
    # Use the final path for both the staged and installed copies. The checksum
    # covers credentials too, without sending their values to the installer.
    contents=$(cksum < "${1:-$config}") || return 1
    printf '%s\n%s\n' "$config" "$contents" | cksum | awk '{print $1 "-" $2}'
}
before=$(revision) || fail UNAVAILABLE
case "$before" in ''|-*) fail UNAVAILABLE;; esac
work=
staged=
lock=
cleanup() {
    [ -z "$staged" ] || rm -f "$staged"
    if [ -n "$work" ]; then rm -f "$work/changes"; rmdir "$work"; fi
    [ -z "$lock" ] || rmdir "$lock"
    :
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
if [ -w "$config" ]; then
    staged=$(mktemp "$dir/.goodwin-wifi.XXXXXX") || staged=
fi
access=readonly
[ -z "$staged" ] || access=writable
plan=/dev/null
if [ "$mode" = save ]; then
    [ "$access" = writable ] || fail READ_ONLY
    mkdir "$dir/.goodwin-wifi-lock" || fail BUSY
    lock=$dir/.goodwin-wifi-lock
    IFS= read -r expected && [ "$expected" = "$before" ] || fail STALE
    work=$(mktemp -d /tmp/.goodwin-wifi.XXXXXX) || fail UNAVAILABLE
    plan=$work/changes
    # Each record is shorter than a legacy ADB terminal line. An explicit
    # terminator prevents a truncated input stream from committing a partial edit.
    while IFS= read -r line && [ "$line" != END ]; do
        printf '%s\n' "$line" >> "$plan" || fail WRITE_FAILED
    done
    [ "$line" = END ] && [ -s "$plan" ] || fail WRITE_FAILED
    cp -p "$config" "$staged" || fail WRITE_FAILED
fi

profiles() {
    awk -v mode="$mode" -v plan="$plan" '
    function clean(s) {
        sub(/^[ \t]+/, "", s); sub(/[ \t\r]+$/, "", s)
        # A quoted SSID or passphrase can contain a literal #.
        if (match(s, /"[^"]*$/)) {
            endquote=RSTART
            if (index(substr(s,1,endquote-1),"\"")) {
                tail=substr(s,endquote+1)
                sub(/^[ \t]*#.*/, "", tail)
                return substr(s,1,endquote) tail
            }
        }
        sub(/[ \t]*#.*/, "", s); return s
    }
    function field(k,v) { print "\t" k "=" v }
    function finish(   security) {
        if (ssid == "") bad=1
        security=(special ? "other" : (mgmt == "NONE" ? "open" :
            ((mgmt == "WPA-PSK" || mgmt == "") && psk ? "psk" : "other")))
        if (mode == "scan") printf "PROFILE\t%d\t%s\t%s\t%s\n", n, prio,security,ssid
        if (mode == "save" && n in order) {
            if (order[n] != "-") field("priority",order[n])
            if (name[n] != "-") field("ssid",name[n])
            if (key[n] != "-") {
                field("key_mgmt",key[n]=="open" ? "NONE" : "WPA-PSK")
                if (key[n]!="open") field("psk",key[n])
            }
        }
    }
    BEGIN {
        while ((getline rec < plan)>0) {
            if (split(rec,a," ") != 4) exit 2
            id=a[1]
            if (id=="new") {
                item=++added; newname[item]=a[3]; newkey[item]=a[4]; newprio[item]=a[2]
            } else {
                if (id !~ /^[0-9]+$/ || id in order) exit 2
                order[id]=a[2]; name[id]=a[3]; key[id]=a[4]
            }
        }
        close(plan); n=-1
    }
    {
        line=$0
        if (line ~ /^[ \t]*network[ \t]*=[ \t]*\{[ \t\r]*(#.*)?$/) {
            if (inside) bad=1
            inside=1; n++; ssid=""; prio=0; mgmt=""; psk=0; special=0
        } else if (inside && line ~ /^[ \t]*\}[ \t\r]*(#.*)?$/) {
            finish(); inside=0
        } else if (inside && match(line,/^[ \t]*[a-zA-Z0-9_]+[ \t]*=/)) {
            k=substr(line,1,RLENGTH-1); gsub(/[ \t]/,"",k)
            v=clean(substr(line,RLENGTH+1))
            if (k=="ssid") ssid=v
            if (k=="priority") prio=v
            if (k=="key_mgmt") mgmt=v
            if (k=="psk") psk=1
            if (k ~ /^(wep_key|eap$|sae_password|mode$)/ && !(k=="mode" && v=="0")) special=1
            if (mode=="save" && n in order &&
                ((k=="priority" && order[n]!="-") || (k=="ssid" && name[n]!="-") ||
                 ((k=="key_mgmt" || k=="psk") && key[n]!="-"))) next
        }
        if (mode=="save") print line
    }
    END {
        if (inside || bad) exit 2
        for (id in order) if (id+0>n) exit 2
        for (i=1;i<=added;i++) {
            print "network={"; field("ssid",newname[i]); field("scan_ssid",1)
            field("priority",newprio[i]); field("key_mgmt",newkey[i]=="open" ? "NONE" : "WPA-PSK")
            if (newkey[i]!="open") field("psk",newkey[i]); print "}"
        }
    }' "$config"
}
if [ "$mode" = scan ]; then
    profiles || fail FORMAT
    [ "$(revision)" = "$before" ] || fail STALE
    echo "GOODWIN_WIFI LIST $access $before"
else
    profiles > "$staged" || fail FORMAT
    expected=$(revision "$staged") && [ -n "$expected" ] || fail WRITE_FAILED
    # Older BusyBox builds on UBIFS provide only the argument-free sync.
    sync || fail WRITE_FAILED
    [ "$(revision)" = "$before" ] || fail STALE
    mv -f "$staged" "$config" || fail WRITE_FAILED
    staged=
    sync || fail UNCONFIRMED
    result=SAVED
    if [ "$transport" = usb ] && [ "$(wpa_cli -i wlan0 reconfigure)" = OK ]; then
        result=RELOADED
    fi
    [ "$(revision)" = "$expected" ] || fail UNCONFIRMED
    echo "GOODWIN_WIFI $result $expected"
fi
