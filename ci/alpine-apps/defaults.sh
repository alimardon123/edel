#!/bin/sh
# defaults.sh REPO EDEL (M10.13), in a privileged alpine container: moves a machine's default apps from
# Flathub to the signed Flatpak repository REPO (its key in REPO.gpg), as `edel update` does on a
# machine that ran an Edel OS from before our own apps. The musl build of the tool, EDEL, first
# installs the text editor and the files app from Flathub, then follows a list that takes them and
# the store from REPO; the editor's data must stay, Flathub's runtimes must go, and with REPO gone
# offline a later move must leave the apps as they are. Needs the network, for Flathub, the
# repository at /src. Prints `DEFAULTS step=... mib=...` and PASS, or FAIL and what is wrong.
set -eu
repo=$1 edel=$2
fail() { echo "FAIL: $*"; exit 1; }
apk add -q flatpak dbus curl busybox-extras >/dev/null
mkdir -p /run/dbus && dbus-daemon --system --fork
. /src/ci/names.sh
busybox-extras httpd -p 127.0.0.1:8097 -h "$repo"
mkdir -p /etc/flatpak/installations.d "$(dirname "$own_apps_repo_file")"
printf '[Installation "edel"]\nPath=%s\nStorageType=harddisk\n' "$default_apps" >/etc/flatpak/installations.d/edel.conf
curl -fsS --retry 5 -o "$flathub_repo_file" https://dl.flathub.org/repo/flathub.flatpakrepo
sed "s|^Url=.*|Url=http://127.0.0.1:8097/|; s|^GPGKey=.*|GPGKey=$(base64 -w0 <"$repo.gpg")|" "/src/features/apps$own_apps_repo_file" >"$own_apps_repo_file"
store=io.github.kolunmi.Bazaar editor=org.gnome.TextEditor files=dev.tchx84.Portfolio
adduser -D person
data=/home/person/.var/app/$editor/data
su person -c "mkdir -p $data && echo kept >$data/note"
apps() { flatpak --installation=edel list --app --columns=application,origin | tr '\t' '=' | sort | paste -sd' ' -; }
# follow STEP FLATHUB OWN: the list of a slot, and what the tool makes of it
follow() {
	printf 'format = 1\nflatpak = [%s]\nflatpak_own = [%s]\n' "$2" "$3" >"$default_apps_list"
	timeout 900 "$edel" boot default-apps >"/tmp/$1" 2>&1 || { cat "/tmp/$1"; fail "edel boot default-apps ended with an error at $1"; }
	echo "DEFAULTS step=$1 mib=$(du -sm "$default_apps" | cut -f1) apps=$(apps | tr ' ' ,)"
}
follow flathub "\"$editor\", \"$files\"" ""
[ "$(apps)" = "$files=edel-apps $editor=edel-apps" ] || { cat /tmp/flathub; fail "Flathub's apps are not there: $(apps)"; }
follow own "" "\"$store\", \"$editor\", \"$files\""
[ "$(apps)" = "$files=edel $store=edel $editor=edel" ] || { cat /tmp/own; fail "the default apps did not all move to our repository: $(apps)"; }
[ "$(cat $data/note)" = kept ] || fail "the editor's data went with the move"
left=$(flatpak --installation=edel list --runtime --columns=application,origin | grep -v 'edel$' || true)
[ -z "$left" ] || fail "Flathub's runtimes stayed though no app uses them: $left"
[ -z "$(flatpak --installation=edel pin | grep '/' || true)" ] || fail "a runtime is pinned, so it would stay after its app goes: $(flatpak --installation=edel pin)"
# offline, a list with an app it lacks makes the tool try, and the move that fails takes nothing
pkill -f 'httpd -p 127.0.0.1:8097'
printf 'format = 1\nflatpak = ["%s"]\nflatpak_own = ["%s", "%s", "org.xfce.mousepad"]\n' $editor $store $files >"$default_apps_list"
https_proxy=http://127.0.0.1:1 timeout 60 "$edel" boot default-apps >/tmp/offline 2>&1 || true
[ "$(apps)" = "$files=edel $store=edel $editor=edel" ] || { cat /tmp/offline; fail "a move that failed offline changed the apps: $(apps)"; }
echo "PASS: the default apps moved from Flathub to our repository with their data, Flathub's runtimes went, and a move offline changed nothing"
