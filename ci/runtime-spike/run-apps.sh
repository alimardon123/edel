#!/bin/sh
# run-apps.sh REPO LIST (the native Alpine apps tests, 2026-12-18), in an alpine container standing for
# the machine: installs every app of LIST (apps.sh's APP lines) from the Flatpak repository REPO, runs
# each once in German on a headless weston and prints a RESULT line: whether it drew, whether it read
# its own German translation, its first frame and its memory. KEEP: when set, a file each app writes
# into its data folder first is checked to be there (crossing.sh's data kept across a branch).
set -u
. /scripts/common.sh
v=$(cut -d. -f1,2 /etc/alpine-release)
# the apps run as a person, not as root (Nautilus refuses root): root installs what they need, then
# the script starts again as that person
if [ "$(id -u)" = 0 ]; then
	apk add -q flatpak dbus weston weston-backend-headless weston-shell-desktop mesa-dri-gallium font-dejavu >/dev/null
	adduser -D -u 1000 person 2>/dev/null || true
	mkdir -p ${HOME_DIR:-/tmp/home}; chown -R person ${HOME_DIR:-/tmp/home}
	exec su person -s /bin/sh -c "HOME_DIR=${HOME_DIR:-} KEEP=${KEEP:-} sh $0 $*"
fi
start_weston
export HOME=${HOME_DIR:-/tmp/home} LANG=de_DE.UTF-8 LANGUAGE=de; mkdir -p $HOME
flatpak --user remote-list | grep -q '^alpine' || flatpak --user remote-add --no-gpg-verify alpine file://$1
grep '^APP .* command=' "$2" >/tmp/list
# the list on its own descriptor, as flatpak and dbus read standard input
while read -r line <&3; do
	id=$(echo "$line" | sed 's/.* id=\([^ ]*\).*/\1/'); layout=$(echo "$line" | sed 's/.* layout=\([^ ]*\).*/\1/')
	domains=$(echo "$line" | sed 's/.* domains=\([^ ]*\).*/\1/'); branch=$(echo "$line" | sed 's/.* branch=\([^ ]*\).*/\1/')
	if flatpak --user info $id >/dev/null 2>&1; then flatpak --user update -y --noninteractive $id </dev/null >/tmp/install.log 2>&1
	else flatpak --user install -y --noninteractive alpine $id </dev/null >/tmp/install.log 2>&1; fi || { echo "RESULT layout=$layout built=$branch base=$v id=$id drew=no installed=no"; tail -3 /tmp/install.log; continue; }
	# the data folder as the app sees it, from inside its sandbox: what an earlier build wrote, then this one
	kept=-; if [ -n "${KEEP:-}" ]; then
		was=$(flatpak run --command=sh $id -c 'cat "$XDG_DATA_HOME/edel-kept" 2>/dev/null; echo "$0" >"$XDG_DATA_HOME/edel-kept"' $branch </dev/null 2>/dev/null)
		kept=no; [ -n "$was" ] && kept=yes
	fi
	sandbox_frame "layout=$layout built=$branch base=$v id=$id kept=$kept" "$domains" dbus-run-session -- env WAYLAND_DEBUG=1 flatpak run $id
done 3</tmp/list
# after a crossing: the runtimes still installed, those no app uses taken away, and what the apps take
if [ -n "${KEEP:-}" ]; then
	flatpak --user uninstall -y --noninteractive --unused </dev/null >/dev/null 2>&1 || true
	echo "KEPT base=$v runtimes=$(flatpak --user list --runtime --columns=ref | paste -sd, -) disk_kib=$(du -sk $HOME/.local/share/flatpak | cut -f1)"
fi
