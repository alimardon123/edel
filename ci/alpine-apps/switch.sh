#!/bin/sh
# switch.sh REPO KEYFILE (roadmap M10.13), in an alpine container standing for the machine: takes each
# app below, with its data, from Flathub's build to ours from the Flatpak repository REPO (signed with
# KEYFILE's key) and back, as the default apps will move. Each build in turn reads the setting and the
# file the build before it left, writes its own, and must draw. Needs the network, for Flathub. Prints
# a SWITCH line for each step and a last PASS or FAIL.
set -u
. "$(dirname "$0")/common.sh"
# an app, then its settings schema and one whole-number or yes/no key of it with the two values written
APPS="org.gnome.Calculator:org.gnome.calculator:accuracy:5:7
org.gnome.TextEditor:org.gnome.TextEditor:show-line-numbers:true:false"
if [ "$(id -u)" = 0 ]; then
	apk add -q flatpak ostree dbus weston weston-backend-headless weston-shell-desktop mesa-dri-gallium font-dejavu >/dev/null
	adduser -D -u 1000 person 2>/dev/null || true
	exec su person -s /bin/sh -c "sh $0 $*"
fi
export HOME=/tmp/home LANG=de_DE.UTF-8 LANGUAGE=de; mkdir -p $HOME
start_weston
flatpak --user remote-add --gpg-import=$2 ours file://$1
flatpak --user remote-add flathub https://dl.flathub.org/repo/flathub.flatpakrepo
fails=0
for line in $APPS; do
	IFS=: read -r id schema key a b <<-X
		$line
	X
	want=-
	for step in flathub:$a ours:$b flathub:$a; do
		remote=${step%:*} next=${step#*:}
		# taken off first, its data folder staying: `install --reinstall` refuses a build made before
		# the one there ("Update is older than current version"), as a month's build of ours can be
		flatpak --user uninstall -y --noninteractive $id </dev/null >/dev/null 2>&1
		flatpak --user install -y --noninteractive $remote $id </dev/null >/tmp/install.log 2>&1 || { echo "FAIL: $id did not install from $remote: $(tail -1 /tmp/install.log)"; fails=$((fails + 1)); continue; }
		from=$(flatpak --user info --show-origin $id)
		in_app() { flatpak run --command=sh $id -c "$1" </dev/null 2>/dev/null; }
		setting=$(in_app "gsettings get $schema $key"); file=$(in_app 'cat "$XDG_DATA_HOME/edel-kept"')
		out=$(sandbox_frame "id=$id from=$from" - dbus-run-session -- env WAYLAND_DEBUG=1 flatpak run $id)
		ok=yes; [ "$from" = $remote ] || ok=no
		[ "$want" = - ] || { [ "$setting" = "$want" ] && [ "$file" = "$want" ]; } || ok=no
		echo "$out" | grep -q ' drew=yes' || { ok=no; echo "$out" | tail -4; }
		echo "SWITCH id=$id from=$from version=$(flatpak --user info $id | sed -n 's/^ *Version: *//p') wanted=$want setting=$setting file=${file:--} drew=$(echo "$out" | sed -n 's/.* drew=\([^ ]*\).*/\1/p') ok=$ok"
		[ $ok = yes ] || fails=$((fails + 1))
		in_app "gsettings set $schema $key $next; echo $next >\"\$XDG_DATA_HOME/edel-kept\""
		want=$next
	done
done
[ $fails = 0 ] || { echo "FAIL: $fails steps lost something"; exit 1; }
echo "PASS: every app moved from Flathub's build to ours and back with its settings and files"
