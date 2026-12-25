#!/bin/sh
# desktop-part.sh PART (roadmap M6.17): runs one part of the desktop tests,
# as CI's matrix does with each of its parts on a runner of its own. The
# parts and their cases are owned here; `desktop-part.sh parts` names them.
# It calls desktop-test.sh with the part's cases. When that fails, it names
# the case that failed, keeps the first try's pictures, log and passed list
# under out/desktop-test/first/ and out/desktop-test-first.log, and runs
# the whole part once more from a fresh boot. The whole part runs again,
# not only the failed case, because cases rely on what earlier cases in the
# part left behind (windows, keys), so one case alone from a fresh boot
# would not be the same test. A part that passes the second time has a
# flaky case: a warning names it, and the step summary lists it. A part
# that fails twice exits 1. A game's frames over their limit do not fail
# the case but are compared with a fixed smooth version once the
# part is done (smooth-compare.sh), and fail the part when that says so,
# with no second run. Run it from the repository root, as
# `sh ci/desktop-part.sh PART`, or with cases of your own choice,
# `sh ci/desktop-part.sh CASE...`, on the image of `build.sh desktop-test`.
set -eu

dir=out/desktop-test
log=out/desktop-test.log
first_log=out/desktop-test-first.log

# parts: the parts' names, one per line.
parts() {
	printf '%s\n' A B C D
}

# cases PART: the part's cases, in the order they run. A part holds every
# case a case relies on (ci/CASES.md), and the four take about as long.
cases() {
	case "$1" in
	A) echo background floating titlebar tiling shape depth text cursor console pointer desktop-menu desktop-files dmabuf outputs compositor \
		panel xwayland layers animations descriptors flash shortcuts workspaces windows launcher menu-shapes menu-files menu-folders search-bar quick notify \
		osd player fallback switcher presets own-presets buttons styles scroll sandbox activation everyday \
		scale rotation resolution sharp touch taps history ;;
	B) echo titlebar console one-screen taskbar app-windows force-quit task-manager dock pins panels panel-edit dockhide snap \
		fullscreen clipboard smoothness frame-rate keyboard settings settings-panels settings-workspaces \
		settings-appearance settings-wallpaper settings-theme settings-accent settings-shape \
		settings-shortcuts settings-unknown factory-reset welcome display sound network firewall power \
		updates portal keyring own-bars capture tray game-session ;;
	C) echo one-screen scheme sun terminal accent contrast wallpaper glass desktop-widgets completion lock \
		lock-edit lock-looks default-apps-keys respawn workspaces-dynamic app-workspaces overview web-app \
		input-method default-apps app-permissions in-use location profiles app-command flatpak suspend lid another-base ;;
	D) echo one-screen release-pictures wakeups device-power screen-off saver memory language settings-tour theme \
		office-fonts profile-office profile-creative profile-developer dev-box profile-gaming ai-agents \
		poweroff weak ;;
	*)
		echo "desktop-part.sh: there is no part $1; the parts are $(parts | tr '\n' ' ')" >&2
		return 2
		;;
	esac
}

case "$*" in
'')
	echo "usage: sh ci/desktop-part.sh PART | CASE... | parts" >&2
	exit 2
	;;
parts)
	parts
	exit 0
	;;
[A-Z])
	chosen=$(cases "$1")
	# shellcheck disable=SC2086 # one word per case
	set -- $chosen
	;;
esac

# judge_smoothness: the games that went over their limit in the run that
# just passed, compared with the reference; ends the part.
judge_smoothness() {
	[ -s "$dir/smooth-over" ] || return 0
	# shellcheck disable=SC2046
	sh ci/smooth-compare.sh $(sort -u "$dir/smooth-over") || exit 1
}

export SMOOTH_COMPARE=1
if sh ci/desktop-test.sh "$@"; then
	judge_smoothness
	exit 0
fi

# Name the case that failed, before the first try's files move. A boot
# that gave no results leaves no done line, and then no passed file either.
case_name=''
if [ ! -e "$log" ] || ! grep -q 'DESKTOP-TEST: done' "$log"; then
	case_name='the boot'
else
	for c in "$@"; do
		if ! grep -qx -- "$c" "$dir/passed" 2>/dev/null; then
			case_name=$c
			break
		fi
	done
	if [ -z "$case_name" ]; then
		case_name='the part'
	fi
fi

# Keep the first try. The second run deletes the pictures and the passed
# list, and overwrites the log.
rm -rf "$dir/first"
mkdir -p "$dir/first"
for f in "$dir"/*.png; do
	[ -e "$f" ] || continue
	mv "$f" "$dir/first/"
done
if [ -e "$dir/passed" ]; then
	cp "$dir/passed" "$dir/first/passed"
fi
if [ -e "$log" ]; then
	mv "$log" "$first_log"
fi

# desktop-test.sh stops its VM when a case fails, but an error under set -e
# may leave the VM running, so make sure no QEMU of the first try is left.
pkill -f 'qemu-system-x86_64.*edel-desktop-grown' || true
sleep 2

echo "== $case_name failed; running this part once more from a fresh boot"
if sh ci/desktop-test.sh "$@"; then
	echo "::warning title=Flaky desktop case::$case_name failed once and passed when the part ran again (first run: out/desktop-test-first.log, out/desktop-test/first/)"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		printf '### Flaky desktop cases\n\n- `%s`: failed once and passed when the part ran again\n' "$case_name" >>"$GITHUB_STEP_SUMMARY"
	fi
	judge_smoothness
	exit 0
fi

echo "FAIL: $case_name failed, and the part failed again on its second run (first run: out/desktop-test-first.log)"
exit 1
