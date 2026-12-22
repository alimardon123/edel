#!/bin/sh
# store.sh REPO (M10.13), in an Alpine container standing for the machine: does the store work from
# inside its sandbox? Installs Bazaar from the Flatpak repository REPO, then has Bazaar itself, its own
# buttons pressed (press.py), install Mousepad from REPO, register its file types with the machine,
# update it to a newer build and remove it, as Flathub's Bazaar does (compared on 2026-12-22). Alpine's
# own Bazaar, built for the machine itself, fails at the file types. Prints a STORE line a step.
set -u
B=io.github.kolunmi.Bazaar M=org.xfce.mousepad
if [ "$(id -u)" = 0 ]; then
	# a machine's: a system bus, portals, a keyring, and a screen with a keyboard, without which Bazaar ends
	apk add -q flatpak ostree dbus sway wtype procps mesa-dri-gallium font-dejavu gsettings-desktop-schemas gnome-keyring xdg-desktop-portal-gtk at-spi2-core py3-gobject3 busybox-extras >/dev/null
	mkdir -p /run/dbus; dbus-daemon --system --fork
	adduser -D -u 1000 person; mkdir -p /tmp/home
	# the repository as it is now, and as it is once Mousepad has a newer build
	cp -r $1 /tmp/now; cp -r $1 /tmp/next
	flatpak build-commit-from --force --no-update-summary --timestamp=NOW --src-ref=app/$M/x86_64/stable /tmp/next app/$M/x86_64/stable >/dev/null
	flatpak build-update-repo /tmp/next >/dev/null
	chown -R person /tmp/home /tmp/now /tmp/next
	busybox-extras httpd -p 127.0.0.1:8099 -h /tmp/now
	exec su person -s /bin/sh -c "https_proxy=${https_proxy:-} http_proxy=${http_proxy:-} no_proxy=${no_proxy:-} sh $0 $1"
fi
export HOME=/tmp/home XDG_RUNTIME_DIR=/tmp/xdg WAYLAND_DISPLAY=wayland-1; cd $HOME
if [ -z "${IN_SESSION:-}" ]; then
	mkdir -p -m 700 $XDG_RUNTIME_DIR; printf 'output HEADLESS-1 mode 1280x800\nseat seat0 fallback true\n' >/tmp/sway.conf
	WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 sway -c /tmp/sway.conf >/tmp/sway.log 2>&1 &
	i=0; while [ $i -lt 100 ] && [ ! -S $XDG_RUNTIME_DIR/wayland-1 ]; do sleep 0.1; i=$((i + 1)); done
	IN_SESSION=1 dbus-run-session -- sh $0 $1 2>/tmp/session.log; exit
fi
f="flatpak --user" shared=$HOME/.local/share/flatpak/exports/share/applications
$f remote-add --no-gpg-verify edel http://127.0.0.1:8099/
$f remote-add --from flathub https://dl.flathub.org/repo/flathub.flatpakrepo
$f install -y --noninteractive edel $B </dev/null >/tmp/install.log 2>&1 || { tail -3 /tmp/install.log; echo "FAIL: the store did not install"; exit 1; }
printf pw | gnome-keyring-daemon --unlock --components=secrets >/dev/null
gdbus call --session --dest org.a11y.Bus --object-path /org/a11y/bus --method org.freedesktop.DBus.Properties.Set org.a11y.Status IsEnabled '<true>' >/dev/null
(wtype -s 100000000 -k Shift_L &)
# within SECONDS CONDITION: waits for it
within() { n=$1; shift; while [ $n -gt 0 ]; do eval "$*" && return 0; sleep 1; n=$((n - 1)); done; return 1; }
act() { gdbus call --session --dest $B --object-path /io/github/kolunmi/Bazaar --method org.gtk.Actions.Activate "$1" "$2" '{}' >/dev/null; }
build() { $f info --show-commit $M 2>/dev/null; }
known() { grep -q "$M" $shared/mimeinfo.cache 2>/dev/null; }
# store LOG: a store of its own for each step, on Mousepad's page: GTK ends an app whose pages change
# while a screen reader walks them (Flathub's Bazaar too, 2026-12-22), and press.py reads as one does
store() {
	act quit '[]' 2>/dev/null; sleep 3; pkill -x bazaar; sleep 1; flatpak run $B >/tmp/$1.log 2>&1 &
	within 60 "gdbus introspect --session --dest $B --object-path /io/github/kolunmi/Bazaar >/dev/null 2>&1"; sleep 25
	act check-for-updates '[]'; sleep 12; act show-app-id "[<'$M'>]"; sleep 6
}
step() { echo "STORE step=$1 ok=$2"; [ "$2" = yes ] || { grep -v '^$' /tmp/$1.log | tail -5; echo "FAIL: the store did not $1 an app"; exit 1; }; }
press() { python3 /alpine-apps/press.py "$1" 20; }
store install; press Install; within 90 '[ -n "$(build)" ]' && step install yes || step install no
grep -q 'Unknown image format' /tmp/install.log && { echo "FAIL: the store cannot draw its pictures: $(grep -o 'Unknown image format.*' /tmp/install.log | sort -u)"; exit 1; }
within 20 known && echo "STORE step=file-types ok=yes" || { echo "FAIL: the machine does not know the file types of an app the store installed"; exit 1; }
first=$(build); cp -r /tmp/next/. /tmp/now/
store update; press Update; within 60 '[ "$(build)" != "$first" ]' && step update yes || step update no
store remove; press 'Uninstall Application'; within 40 '[ -z "$(build)" ]' && step remove yes || step remove no
within 20 '! known' && echo "PASS: the store installed, updated and removed an app from inside its sandbox" || echo "FAIL: the machine still knows a removed app's file types"
