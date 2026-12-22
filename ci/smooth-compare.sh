#!/bin/sh
# smooth-compare.sh CASE...: tells a slower Edel OS from a slow runner, for
# the desktop test cases whose games went over game_work_p99_extra_ms
# (smoothness, frame-rate; desktop-part.sh calls it with them). It builds
# the desktop test image of the reference, the fixed smooth version
# game_smooth_reference names, then boots this version and that one in turn
# on this runner, twice each, and times 5 games in every boot. The two take
# turns in the order new, ref, ref, new, so a runner that grows slower or
# faster weighs on both alike. A case whose median game is over the limit
# fails when it is also more than game_work_p99_worse_ms worse than the
# reference's; else the runner is slow, not this version. The numbers and the
# measurements behind them are in ci/budgets.toml.
#
# The reference is built from its own tree in ../edel-reference, sharing
# the cargo caches: its sources are unpacked with today's time, so cargo
# builds our programs again rather than taking this version's. Both images
# are played by this checkout's test scripts.
#
#   sh ci/smooth-compare.sh smoothness frame-rate
#   sh ci/smooth-compare.sh --self-test   check the verdict on fixed numbers
#
# Needs what ci/build.sh and ci/desktop-test.sh need, ALPINE (the build
# container's image), and the desktop archive of ci/vm-tests.sh or
# ci/build.sh desktop-test.
set -eu
. ci/budgets.sh

# verdict CASE FILE LIMIT WORSE: FILE has a "new|ref CASE MS" line for each
# game. Prints both medians and ends 0 when the change passes, 1 when it is
# slower, 2 when a side has no games.
verdict() {
	sort -k3,3n "$2" | awk -v c="$1" -v limit="$3" -v worse="$4" '
		$2 == c { v[$1, ++n[$1]] = $3; all[$1] = all[$1] " " $3 }
		function median(side,  k) {
			k = n[side]
			return k % 2 ? v[side, (k + 1) / 2] : (v[side, k / 2] + v[side, k / 2 + 1]) / 2
		}
		END {
			if (!n["new"] || !n["ref"]) { print c ": no games timed on one side"; exit 2 }
			a = median("new"); b = median("ref")
			slower = (a > limit && a - b > worse)
			printf "%s: the slowest 1 percent of our work came %.2f ms after the median with this change (%d games:%s) and %.2f ms in the reference (%d games:%s); ", c, a, n["new"], all["new"], b, n["ref"], all["ref"]
			if (slower) printf "over the budget of %s ms and more than %s ms worse than the reference, so games got less smooth\n", limit, worse
			else if (a > limit) printf "over the budget of %s ms, but at most %s ms worse than the reference, so the runner is slow\n", limit, worse
			else printf "within the budget of %s ms\n", limit
			exit slower
		}'
}

self_test() {
	tmp=$(mktemp)
	trap 'rm -f "$tmp"' EXIT
	fails=0
	# try WANT WHAT NEW OLD: the verdict's status on two lists of games.
	try() {
		: >"$tmp"
		for ms in $3; do echo "new smoothness $ms" >>"$tmp"; done
		for ms in $4; do echo "ref smoothness $ms" >>"$tmp"; done
		# Another case's games never count.
		echo "new frame-rate 99" >>"$tmp"
		got=0
		said=$(verdict smoothness "$tmp" 2.5 1.5) || got=$?
		if [ "$got" = "$1" ]; then
			echo "PASS: $2 -> $got"
		else
			echo "FAIL: $2: wanted $1, got $got ($said)"
			fails=$((fails + 1))
		fi
	}
	try 0 "a slow runner, both sides over the limit" "4.48 4.53 4.00 4.74" "4.20 2.98 4.08 3.98"
	try 1 "a slower change on a quiet runner" "3.70 3.62 3.81 3.77" "0.69 0.77 0.81 0.97"
	try 1 "a slower change on a slow runner" "7.10 6.90 7.40 6.80" "4.20 2.98 4.08 3.98"
	try 0 "slower than before but within the limit" "2.40 2.30 2.45" "0.60 0.70 0.65"
	try 0 "just over the limit where the reference is just under it" "2.55 2.69 2.84" "2.41 2.49 2.70"
	try 1 "small slowdowns that added up, on a quiet runner" "2.70 2.60 2.65" "0.80 0.70 0.75"
	try 1 "a 4 ms stall every 50 frames, the reference at the limit" "4.09 4.11 4.13" "2.40 2.50 2.55"
	try 0 "one long stall among good games" "0.70 9.50 0.80" "0.60 0.70 0.65"
	try 1 "numbers sorted as numbers, not as text" "10.2 11.4 9.8" "2.10 2.30 2.20"
	try 2 "no games from the reference" "3.10 3.20" ""
	[ "$fails" = 0 ] || exit 1
}

if [ "${1:-}" = --self-test ]; then
	self_test
	exit 0
fi
if [ "$#" -eq 0 ]; then
	echo "usage: sh ci/smooth-compare.sh CASE... | --self-test" >&2
	exit 2
fi

limit=$(budget game_work_p99_extra_ms)
worse=$(budget game_work_p99_worse_ms)
new_image=$PWD/out/desktop-test/edel-desktop-x86_64.img
reference=$(dirname "$PWD")/edel-reference
work=out/smooth-compare
games=$work/games
rm -rf "$work"
mkdir -p "$work"
: >"$games"

echo "== $*: over the budget of $limit ms; building the reference to compare on this runner"
began=$(date +%s)
ref=$(budget game_smooth_reference | tr -d '"')
# CI's checkout holds one commit.
git rev-parse -q --verify "$ref^{commit}" >/dev/null || git fetch -q --depth=1 origin "$ref"
# Whether the two compositors differ at all, for the log: a change that
# leaves it alone can still slow a game through what runs beside it.
compositor=target/release/edel-compositor
new_sum=$(cat out/desktop-test/compositor.cksum)
rm -rf "$reference"
mkdir -p "$reference/out"
git archive "$ref" | tar -x -m -C "$reference"
[ ! -d out/packages ] || cp -a out/packages "$reference/out/"
docker run --rm --privileged -e EDEL_VERSION -v "$reference:/src" -v "$PWD/target:/src/target" \
	-v "$PWD/.cargo-home:/src/.cargo-home" -w /src "$ALPINE" sh ci/build.sh desktop-test >"$work/build.log" 2>&1 || {
	tail -n 40 "$work/build.log"
	echo "FAIL: the reference ($ref) did not build, so nothing says whether the runner or the change is slow"
	exit 1
}
differs='another compositor'
[ "$(cksum <"$compositor")" != "$new_sum" ] || differs='the same compositor'
echo "built $ref in $(($(date +%s) - began)) s: $differs"

boot=0
for side in new ref ref new; do
	boot=$((boot + 1))
	image=$new_image
	[ "$side" = new ] || image=$reference/out/desktop-test/edel-desktop-x86_64.img
	dir=$work/$boot-$side
	DESKTOP_TEST_DIR=$dir DESKTOP_TEST_IMAGE=$image SMOOTH_GAMES=5 SMOOTH_COMPARE='' \
		sh ci/desktop-test.sh one-screen "$@" >"$dir.out" 2>&1 || {
		tail -n 60 "$dir.out"
		echo "FAIL: boot $boot of the comparison ($side) timed no games"
		exit 1
	}
	sed "s/^/$side /" "$dir/smooth-times" >>"$games"
	echo "boot $boot, $side: $(tr '\n' ' ' <"$dir/smooth-times")"
done

failed=0
for c in "$@"; do
	status=0
	said=$(verdict "$c" "$games" "$limit" "$worse") || status=$?
	if [ "$status" = 0 ]; then
		echo "PASS: $said"
	else
		echo "FAIL: $said"
		failed=1
	fi
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		printf '### A game compared with the reference\n\n%s\n' "$said" >>"$GITHUB_STEP_SUMMARY"
	fi
done
echo "the comparison took $(($(date +%s) - began)) s"
exit "$failed"
