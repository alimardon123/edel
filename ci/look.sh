#!/bin/sh
# A picture of the desktop as the release draws it, without a VM: builds
# the compositor, shell-ui, Settings, the Task Manager and the terminal inside the Alpine release the base
# feature names, with the packages and files of the desktop's UI features and bash,
# runs them nested under Xvfb at the VM tests' 1280x800, and keeps a
# screenshot. The host's own GTK, libadwaita and fonts draw a different
# picture (an older libadwaita lays rows out otherwise, and without the
# shell feature's gtk.css Settings misses our look), so UI work shows
# pictures from here while coding and CI's desktop tests prove them.
#
#   sh ci/look.sh NAME [COMMAND...]
#   sh ci/look.sh location edel-settings --page location
#
# keeps out/look/NAME.png; with no COMMAND, the desktop alone;
# EDEL_LOOK_SCROLL=N scrolls a long page N wheel steps first, and
# EDEL_LOOK_DO=LINE runs a shell line just before the picture, such as
# 'press Super_L; click 640 300' for a menu; EDEL_LOOK_SCALE=2 draws the
# same screen with twice the pixels, for a picture people look at; EDEL_LOOK_SIZE=1920x1080 is another
# screen, EDEL_LOOK_SETTINGS='[appearance]\nmode = "dark"' the person's settings, and EDEL_EFFECTS=full the glass of a real graphics card. Needs a
# Docker daemon and the Alpine mirror; the first run builds for some
# minutes, later runs reuse target/look.
set -eu

[ $# -ge 1 ] || {
	echo "usage: sh ci/look.sh NAME [COMMAND...]" >&2
	exit 2
}

# The desktop's UI features: their packages and their files over the root.
features="completion fonts graphics compositor shell settings task-manager terminal wallpapers apps"

if [ -z "${EDEL_LOOK_INSIDE:-}" ]; then
	branch=$(sed -n 's/^branch = "v\(.*\)"$/\1/p' features/base.toml)
	packages=$(for f in $features; do
		sed -n 's/^packages = \[\(.*\)\]$/\1/p' "features/$f.toml"
	done | tr -d '",' | tr '\n' ' ' | sed 's/font-noto-mono-symbols/font-nerd-fonts-symbols py3-fonttools/')
	# One image per package list, so later runs start at once.
	tag=edel-look:$(echo "$branch $packages $(sed -n '/apk add/,/x11$/p' ci/look.sh; cat packages/font-noto-mono-symbols/*)" | cksum | cut -d' ' -f1)
	proxy=
	for v in HTTPS_PROXY HTTP_PROXY https_proxy http_proxy NO_PROXY no_proxy EDEL_LOOK_WAIT EDEL_LOOK_FLOAT EDEL_LOOK_SCROLL EDEL_LOOK_DO EDEL_LOOK_SCALE EDEL_LOOK_SIZE EDEL_LOOK_SETTINGS EDEL_EFFECTS; do
		eval "[ -n \"\${$v:-}\" ]" && proxy="$proxy -e $v"
	done
	ca=
	[ -e /root/.ccr/ca-bundle.crt ] && ca="-v /root/.ccr/ca-bundle.crt:/etc/ssl/certs/ca-certificates.crt:ro"
	if ! docker image inspect "$tag" >/dev/null 2>&1; then
		docker rm -f edel-look-setup >/dev/null 2>&1 || true
		# shellcheck disable=SC2086
		docker run --name edel-look-setup --network host $proxy $ca "alpine:$branch" \
			apk add --no-cache $packages cargo pkgconf zig eudev-dev libinput-dev libseat-dev libxkbcommon-dev mesa-dev \
			gtk4.0-dev libadwaita-dev xvfb imagemagick xdotool dbus dbus-x11 libx11 libxcursor libxrandr libxi libxkbcommon-x11
		docker commit edel-look-setup "$tag-bare" >/dev/null
		docker rm edel-look-setup >/dev/null
		# Our own monospace font (packages/font-noto-mono-symbols), in the
		# place of the two it is made of, by its own recipe.
		docker run --name edel-look-setup -v "$PWD/packages:/packages:ro" "$tag-bare" sh -c '
			set -e
			. /packages/font-noto-mono-symbols/APKBUILD
			cd "$(mktemp -d)" && cp /packages/font-noto-mono-symbols/merge.py . && build && package
			rm -r /usr/share/fonts/nerd-fonts /usr/share/fonts/noto/NotoSansMono-*'
		docker commit edel-look-setup "$tag" >/dev/null
		docker rm edel-look-setup >/dev/null
	fi
	# shellcheck disable=SC2086
	exec docker run --rm --network host -e EDEL_LOOK_INSIDE=1 $proxy $ca -v "$PWD:/src" -w /src "$tag" sh ci/look.sh "$@"
fi

. ci/names.sh
name=$1
shift
export CARGO_HOME=/src/.cargo-home CARGO_TARGET_DIR=/src/target/look
cargo build --locked -p edel-compositor -p edel-shell-ui -p edel-settings -p edel-task-manager -p edel-terminal -p edel-testclient --features edel-compositor/winit
for f in $features; do
	[ -d "features/$f" ] && cp -a "features/$f/." /
done
# Every feature file a desktop machine keeps, since Settings shows a page
# only where its feature is: the image's own and, as the desktop is an
# add-on (M8.17c), the desktop add-on's file and its features, which hold
# Layout, Notifications and the other desktop pages.
mkdir -p "$share_dir/features"
for f in $(sed -n 's/^features = \[\(.*\)\]$/\1/p' images/edel.toml features/desktop.toml | tr -d '",') desktop; do
	cp "features/$f.toml" "$share_dir/features/"
done
fc-cache -f >/dev/null

work=$(mktemp -d)
mkdir -m 700 "$work/run" "$work/home"
# Where the compositor says its effects tier, which decides the shadows.
mkdir -p "$session_dir"
cp -a /etc/skel/. "$work/home/"
# The person the app menu and the lock screen name.
echo "ali:x:1000:1000:Ali:$work/home:/bin/bash" >>/etc/passwd
export DISPLAY=:74 XDG_RUNTIME_DIR="$work/run" HOME="$work/home" USER=ali
export PATH="$CARGO_TARGET_DIR/debug:$PATH" LIBGL_ALWAYS_SOFTWARE=1
scale=${EDEL_LOOK_SCALE:-1}
size=${EDEL_LOOK_SIZE:-1280x800}
wide=${size%x*} high=${size#*x}
if [ "$scale" != 1 ]; then
	export WINIT_X11_SCALE_FACTOR="$scale"
fi
mkdir -p "$HOME/.config/edel"
{
	printf 'format = 1\n'
	[ "$scale" = 1 ] || printf '[displays.winit]\nscale = %s\n' "$scale"
	printf '%b\n' "${EDEL_LOOK_SETTINGS:-}"
} >"$HOME/.config/edel/$settings_name"
# at X Y: moves the pointer there, in the desktop's own pixels.
at() { xdotool mousemove $(($1 * scale)) $(($2 * scale)); }
Xvfb "$DISPLAY" -screen 0 $((wide * scale))x$((high * scale))x24 -nolisten tcp >"$work/xvfb.log" 2>&1 &
sleep 1
eval "$(dbus-launch --sh-syntax)"
# Apps ask the portal whether the desktop is dark, which D-Bus starts.
export XDG_CURRENT_DESKTOP=Edel
edel-compositor >"$work/compositor.log" 2>&1 &

# wait_for TEXT SECONDS: until the compositor's log has a line with TEXT.
wait_for() {
	n=0
	until grep -q "$1" "$work/compositor.log"; do
		n=$((n + 1))
		if [ "$n" -gt $(($2 * 5)) ]; then
			echo "ci/look.sh: no \"$1\" from the compositor within $2 s; its log:" >&2
			cat "$work/xvfb.log" "$work/compositor.log" "$work/command.log" >&2 2>/dev/null || true
			exit 1
		fi
		sleep 0.2
	done
}
wait_for 'listening on wayland-' 30
# The nested window opens at 1280x800; nothing manages it, so it is told.
if [ "$size" != 1280x800 ]; then
	xdotool search --onlyvisible --name . windowsize $((wide * scale)) $((high * scale))
fi
WAYLAND_DISPLAY=$(sed -n 's/^edel-compositor: listening on //p' "$work/compositor.log" | head -n 1)
export WAYLAND_DISPLAY
dbus-update-activation-environment WAYLAND_DISPLAY XDG_CURRENT_DESKTOP XDG_RUNTIME_DIR HOME
wait_for 'edel-shell-ui: panel ' 30
if [ $# -gt 0 ]; then
	"$@" >"$work/command.log" 2>&1 &
	wait_for 'mapped window ' 60
	# Maximized, as CI's Settings tour photographs each page: a click on
	# the title bar's maximize button, from the place the compositor gave.
	if [ -z "${EDEL_LOOK_FLOAT:-}" ]; then
		set -- $(sed -n 's/^edel-compositor: mapped window .* at \([0-9]*\),\([0-9]*\) \([0-9]*\)x[0-9]*$/\1 \2 \3/p' "$work/compositor.log" | tail -n 1)
		[ $# -ge 3 ] || {
			echo "ci/look.sh: no place for the window in the compositor's log" >&2
			cat "$work/compositor.log" >&2
			exit 1
		}
		# The bar's middle row, from the title bar token; its maximize
		# button is the second from the right in the default layout.
		bar=$(awk '/^\[/ { size = ($0 == "[size]") } size && /^title_bar *=/ { print $3; exit }' design/tokens.toml)
		sleep 1
		at $(($1 + $3 - 41)) $(($2 - bar / 2))
		xdotool click 1
		at $((wide - 1)) 400
	fi
fi
# EDEL_LOOK_SCROLL=N turns the wheel N steps down over the window's
# middle, for the lower part of a long page.
if [ -n "${EDEL_LOOK_SCROLL:-}" ]; then
	sleep 2
	at 740 450
	i=0
	while [ "$i" -lt "$EDEL_LOOK_SCROLL" ]; do
		xdotool click 5
		i=$((i + 1))
	done
	at $((wide - 1)) 400
fi
# press KEY... and click X Y [BUTTON] for EDEL_LOOK_DO: keys reach the
# nested compositor once its window has the focus.
press() {
	at $((wide - 1)) 400
	xdotool windowfocus "$(xdotool getmouselocation --shell | sed -n 's/^WINDOW=//p')"
	xdotool key --delay 80 "$@"
}
click() {
	at "$1" "$2"
	sleep 0.2
	xdotool click "${3:-1}"
}
if [ -n "${EDEL_LOOK_DO:-}" ]; then
	sleep 2
	eval "$EDEL_LOOK_DO"
fi
# Let the window's first frames and the panel's redraw land.
sleep "${EDEL_LOOK_WAIT:-4}"
mkdir -p out/look
cp "$work/compositor.log" "out/look/$name.log"
import -display "$DISPLAY" -window root "out/look/$name.png"
# Hand the files back to the checkout's owner, as ci/build.sh does.
chown -R "$(stat -c %u:%g /src)" target/look .cargo-home out/look
echo "ci/look.sh: kept out/look/$name.png"
