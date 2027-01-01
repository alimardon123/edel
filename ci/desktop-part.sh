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
# that fails twice exits 1, after the cases behind the failed one have run
# too, so one run of CI names every failure; what they leave is under
# out/desktop-test/first/after/. A game's frames over their limit do not fail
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
	B) echo titlebar console one-screen taskbar app-windows force-quit task-manager own-terminal own-files dock pins panels panel-edit dockhide snap \
		fullscreen clipboard smoothness frame-rate keyboard settings settings-panels settings-workspaces \
		settings-appearance settings-wallpaper settings-theme settings-accent settings-shape \
		settings-shortcuts settings-unknown factory-reset welcome display sound network firewall power \
		updates portal keyring own-bars capture tray game-session ;;
	C) echo one-screen disks servers scheme sun terminal accent contrast wallpaper glass desktop-widgets completion lock \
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

# failed_case CASE...: names the case the run of these cases failed in. A
# boot that gave no results leaves no done line, and no passed file either.
failed_case() {
	if [ ! -e "$log" ] || ! grep -q 'DESKTOP-TEST: done' "$log"; then
		echo 'the boot'
		return
	fi
	for c in "$@"; do
		if ! grep -qx -- "$c" "$dir/passed" 2>/dev/null; then
			echo "$c"
			return
		fi
	done
	echo 'the part'
}

# files_to FOLDER: moves a run's pictures, passed list and log into FOLDER,
# as the next run deletes or overwrites them.
files_to() {
	mkdir -p "$1"
	for f in "$dir"/*.png "$dir/passed" "$dir/pictures" "$log"; do
		if [ -e "$f" ]; then mv "$f" "$1/"; fi
	done
}

# stop_left_vm: desktop-test.sh stops its VM when a case fails, but an error
# under set -e may leave it running, so make sure none is left.
stop_left_vm() {
	pkill -f 'qemu-system-x86_64.*edel-desktop-grown' || true
	sleep 2
}

# run_after CASE CASES...: runs the cases behind CASE, one-screen before
# them where it or outputs, which leaves one screen too, came before CASE,
# and goes on behind each that fails.
# The part has failed already, so this only tells what else does. A case
# may miss what CASE would have left, which the line before them says.
run_after() {
	behind=$1
	shift
	begins=''
	for ran in "$@"; do
		[ "$ran" != "$behind" ] || break
		case "$ran" in one-screen | outputs) begins=one-screen ;; esac
	done
	# Without its beginning no case behind it would tell anything.
	[ "$behind" != one-screen ] || return 0
	while :; do
		while [ $# -gt 0 ] && [ "$1" != "$behind" ]; do shift; done
		[ $# -gt 1 ] || return 0
		shift
		stop_left_vm
		echo "== the cases behind $behind, which failed, from a fresh boot; one of them may fail only for what $behind did not leave"
		# shellcheck disable=SC2086 # begins is one word or none
		if sh ci/desktop-test.sh $begins "$@"; then
			files_to "$dir/first/after"
			return 0
		fi
		# shellcheck disable=SC2086
		behind=$(failed_case $begins "$@")
		files_to "$dir/first/after"
		also="${also:-} $behind"
		# Without its beginning no case behind it would tell anything.
		[ "$behind" != "$begins" ] || return 0
	done
}

case_name=$(failed_case "$@")

# Keep the first try.
rm -rf "$dir/first"
files_to "$dir/first"
if [ -e "$dir/first/${log##*/}" ]; then
	mv "$dir/first/${log##*/}" "$first_log"
fi
stop_left_vm

echo "== $case_name failed; running this part once more from a fresh boot"
if sh ci/desktop-test.sh "$@"; then
	echo "::warning title=Flaky desktop case::$case_name failed once and passed when the part ran again (first run: out/desktop-test-first.log, out/desktop-test/first/)"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		printf '### Flaky desktop cases\n\n- `%s`: failed once and passed when the part ran again\n' "$case_name" >>"$GITHUB_STEP_SUMMARY"
	fi
	judge_smoothness
	exit 0
fi

again=$(failed_case "$@")
kept=$(mktemp -d)
files_to "$kept"
run_after "$again" "$@"
# The second run's own files are the part's, as in a run that passed.
for f in "$kept"/*; do
	case "$f" in
	*/"${log##*/}") mv "$f" "$log" ;;
	*) [ ! -e "$f" ] || mv "$f" "$dir/" ;;
	esac
done
[ -z "${also:-}" ] || echo "FAIL: behind $again these failed too:$also"
echo "FAIL: $case_name failed, and the part failed again on its second run (first run: out/desktop-test-first.log)"
exit 1
