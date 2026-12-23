#!/bin/sh
# run-apps.sh REPO LIST (the native Alpine apps tests, 2026-12-18), in an Alpine, Debian or Fedora
# container standing for the machine: installs every app of LIST (apps.sh's APP lines) from the Flatpak repository REPO, runs
# each once in German on a headless weston and prints a RESULT line: whether it drew, whether it read
# its own German translation, whether the app menu shows it, its first frame and its memory. KEEP: when set, a file each app writes
# into its data folder first is checked to be there (the crossing's data kept across a branch). UNDO:
# an app ID taken back to its previous build afterwards, as Settings' undo does (M7.20), checking it
# still runs and that no other app changed. GPG_KEY: as below.
set -u
. "$(dirname "$0")/common.sh"
if [ -f /etc/alpine-release ]; then v=$(cut -d. -f1,2 /etc/alpine-release); else v=$(. /etc/os-release; echo $ID-$VERSION_ID); fi
# the apps run as a person, not as root (Nautilus refuses root): root installs what they need, then
# the script starts again as that person
if [ "$(id -u)" = 0 ]; then
	# the machine's own Flatpak, compositor and graphics, from its own packages
	if command -v apk >/dev/null; then
		apk add -q flatpak dbus weston weston-backend-headless weston-shell-desktop mesa-dri-gallium font-dejavu >/dev/null
		adduser -D -u 1000 person 2>/dev/null || true
	else
		if command -v apt-get >/dev/null; then
			DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends flatpak dbus weston libgl1-mesa-dri fonts-dejavu-core procps ostree >/dev/null
		else dnf install -y -q --setopt=install_weak_deps=False --disablerepo=fedora-cisco-openh264 flatpak dbus-daemon dbus-tools weston mesa-dri-drivers dejavu-sans-fonts procps-ng ostree util-linux >/dev/null; fi
		useradd -m -u 1000 person 2>/dev/null || true
		# a system bus, as every such machine has: their Flatpak asks it about parental controls before it installs
		mkdir -p /run/dbus; dbus-daemon --system --fork
	fi
	# the machine's own Flatpak store, as installing Flatpak makes it there; Flatpak 1.14 looks into it
	flatpak --system remote-list >/dev/null 2>&1 || true
	mkdir -p ${HOME_DIR:-/tmp/home}; chown -R person ${HOME_DIR:-/tmp/home}
	exec su person -s /bin/sh -c "HOME_DIR=${HOME_DIR:-} KEEP=${KEEP:-} UNDO=${UNDO:-} GPG_KEY=${GPG_KEY:-} sh $0 $*"
fi
# OWN_COMPOSITOR: a compositor is already running at WAYLAND_DISPLAY (ours, oldest.sh), so no weston
[ -n "${OWN_COMPOSITOR:-}" ] || start_weston
# OWN_SESSION: the person's own D-Bus session and portals run too (oldest-image.sh), so no bus is made for each app
bus="dbus-run-session --"; [ -z "${OWN_SESSION:-}" ] || bus=env
export HOME=${HOME_DIR:-/tmp/home} LANG=de_DE.UTF-8 LANGUAGE=de; mkdir -p $HOME
# GPG_KEY: the repository's public key, so every commit's signature is checked as a machine checks it
verify=--no-gpg-verify; [ -z "${GPG_KEY:-}" ] || verify=--gpg-import=$GPG_KEY
flatpak --user remote-list | grep -q '^alpine' || flatpak --user remote-add $verify alpine file://$1
grep '^APP .* command=' "$2" >/tmp/list
# the list on its own descriptor, as flatpak and dbus read standard input
while read -r line <&3; do
	# a compositor that stopped is started again, and says why it stopped
	[ -n "${OWN_COMPOSITOR:-}" ] || pgrep -x weston >/dev/null || { echo "WESTON restarted: $(tail -2 /tmp/weston.log | tr '\n' ' ')"; start_weston; }
	id=$(echo "$line" | sed 's/.* id=\([^ ]*\).*/\1/'); layout=$(echo "$line" | sed 's/.* layout=\([^ ]*\).*/\1/')
	domains=$(echo "$line" | sed 's/.* domains=\([^ ]*\).*/\1/'); branch=$(echo "$line" | sed 's/.* branch=\([^ ]*\).*/\1/')
	# what installing it took: the time, and what the installation grew by (the files it fetched,
	# unpacked; a file another app already brought is not fetched again)
	before=$(du -sk $HOME/.local/share/flatpak 2>/dev/null | cut -f1); t0=$(ms)
	if flatpak --user info $id >/dev/null 2>&1; then flatpak --user update -y --noninteractive $id </dev/null >/tmp/install.log 2>&1
	else flatpak --user install -y --noninteractive alpine $id </dev/null >/tmp/install.log 2>&1; fi || { echo "RESULT layout=$layout built=$branch base=$v id=$id drew=no installed=no"; tail -3 /tmp/install.log; continue; }
	install="install_ms=$(($(ms) - t0)) added_kib=$(($(du -sk $HOME/.local/share/flatpak | cut -f1) - ${before:-0}))"
	# whether the machine's app menu shows it, with its icon, and whether it has the certificates
	# secure connections are checked with
	x=$HOME/.local/share/flatpak/exports/share; menu=no
	[ -e $x/applications/$id.desktop ] && ls $x/icons/hicolor/*/apps/$id.* >/dev/null 2>&1 && menu=yes
	certs=$(flatpak run --command=sh $id -c '[ -s /etc/ssl/certs/ca-certificates.crt ] && echo yes || echo no' </dev/null 2>/dev/null)
	# whether its own font list came ready made, so its first opening makes none, and the machine's fonts show
	fonts=$(flatpak run --command=sh $id -c 'fc-cache -v 2>/dev/null | grep -q "^/usr/share/fonts.*: caching" || { fc-list | grep -q /run/host/fonts && echo yes; }' </dev/null 2>/dev/null) || true
	# the data folder as the app sees it, from inside its sandbox: what an earlier build wrote, then this one
	kept=-; if [ -n "${KEEP:-}" ]; then
		was=$(flatpak run --command=sh $id -c 'cat "$XDG_DATA_HOME/edel-kept" 2>/dev/null; echo "$0" >"$XDG_DATA_HOME/edel-kept"' $branch </dev/null 2>/dev/null)
		kept=no; [ -n "$was" ] && kept=yes
	fi
	# nobody is there to answer in the person's own session: its place and camera are refused
	# beforehand, or an app's question lies over the others (the desktop tests' location case asks)
	if [ -n "${OWN_SESSION:-}" ]; then flatpak permission-set location location $id NONE 0; flatpak permission-set devices camera $id no; fi </dev/null
	sandbox_frame "layout=$layout built=$branch base=$v id=$id kept=$kept menu=$menu certs=${certs:-no} fonts=${fonts:-no} $install" "$domains" $bus env WAYLAND_DEBUG=1 flatpak run $id
done 3</tmp/list
echo "INSTALLED base=$v disk_kib=$(du -sk $HOME/.local/share/flatpak | cut -f1)"
# after a crossing: the runtimes still installed, those no app uses taken away, and what the apps take
if [ -n "${KEEP:-}" ]; then
	flatpak --user uninstall -y --noninteractive --unused </dev/null >/dev/null 2>&1 || true
	echo "KEPT base=$v runtimes=$(flatpak --user list --runtime --columns=ref | paste -sd, -) disk_kib=$(du -sk $HOME/.local/share/flatpak | cut -f1)"
fi
# undo each app of UNDO (comma separated), one at a time: back to its previous build, which names the
# previous branch's runtime again, run on the data the newer build wrote; no other app may change
for u in $(echo "${UNDO:-}" | tr , ' '); do
	commits() { flatpak --user list --app --columns=application,active | grep -v "^$u[[:space:]]" | sort; }
	commits >/tmp/before
	prev=$(ostree --repo=$1 log app/$u/x86_64/stable | sed -n 's/^commit //p' | sed -n 2p)
	flatpak --user update -y --noninteractive --commit=$prev $u </dev/null >/tmp/undo.log 2>&1 || tail -3 /tmp/undo.log
	commits >/tmp/after
	now=$(flatpak --user info --show-commit $u)
	others=$(diff /tmp/before /tmp/after | grep -c '^[<>]' || true)
	sandbox_frame "undo id=$u back=$([ "$now" = "$prev" ] && echo yes || echo no) others_changed=$others" - dbus-run-session -- env WAYLAND_DEBUG=1 flatpak run $u
done
