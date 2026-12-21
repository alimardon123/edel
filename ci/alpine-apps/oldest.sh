#!/bin/sh
# sh ci/alpine-apps/oldest.sh [--self-test] (M10.16, the workflow "Alpine's own apps", monthly):
# do the oldest builds of Alpine's own apps still run on today's desktop? The apps of apps.list
# not marked hold are built, each carrying its own libraries, from the oldest Alpine branch the
# test reaches (six before features/base.toml's, standing for the first build ever published
# until the repository is published and its history can give it), run first on that branch's own
# weston, where they were made to run, then on our own compositor from this commit (nested in
# Xvfb, the desktop's own window server and shell, as the person meets them). Each app that drew
# in its own time must draw on ours; one that does not fails the run, naming the Wayland
# interfaces it bound in its own time that ours does not offer. Run as a person, not root, by one
# who may use Docker, after:
#   cargo build --locked -p edel-compositor -p edel-shell-ui --features edel-compositor/winit
# Writes out/oldest/results.txt and summary.md (and the run's summary in CI).
set -eu
cd "$(dirname "$0")/../.."

# missing BOUND OFFERED: the interfaces of BOUND not in OFFERED (comma lists), comma separated
missing() {
	for i in $(echo "$1" | tr , ' '); do
		[ "$i" = - ] && continue
		case ",$2," in *",$i,"*) ;; *) echo "$i" ;; esac
	done | paste -sd, -
}

# judge THEN NOW: compares two files of run-apps.sh's RESULT lines, the apps' own time and ours;
# prints one PASS, NOTE or FAIL line an app, and returns 1 when one failed
judge() {
	failed=0
	while read -r line; do
		case $line in "RESULT "*) ;; *) continue ;; esac
		f() { echo "$line" | sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
		id=$(f id) built=$(f built); [ "$(f drew)" = yes ] || { echo "SKIP: $id did not draw in its own time, on Alpine $built"; continue; }
		now=$(grep " id=$id " "$2" | head -1)
		g() { echo "$now" | sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
		gone=$(missing "$(f binds)" "$(g offered)")
		if [ "$(g drew)" = yes ]; then
			if [ -n "$gone" ]; then echo "NOTE: $id, built from Alpine $built, draws here; it bound $gone in its own time, which this desktop does not offer"
			else echo "PASS: $id, built from Alpine $built, draws here"; fi
		else
			failed=1
			if [ -n "$gone" ]; then echo "FAIL: $id, built from Alpine $built, no longer draws: it needs $gone, which this desktop does not offer"
			else echo "FAIL: $id, built from Alpine $built, no longer draws, though this desktop offers every interface it bound"; fi
		fi
	done <"$1"
	return $failed
}

if [ "${1:-}" = --self-test ]; then
	t=$(mktemp -d)
	{
		echo "INSTALLED base=3.19 disk_kib=1"
		echo "RESULT layout=self built=3.19 base=3.19 id=org.edel.Kept drew=yes translated=yes first_frame_ms=1 pss_kib=1 binds=wl_compositor,xdg_wm_base offered=wl_compositor,xdg_wm_base"
		echo "RESULT layout=self built=3.19 base=3.19 id=org.edel.Planted drew=yes translated=yes first_frame_ms=1 pss_kib=1 binds=wl_compositor,wp_planted_v1,xdg_wm_base offered=wl_compositor,wp_planted_v1,xdg_wm_base"
		echo "RESULT layout=self built=3.19 base=3.19 id=org.edel.Broken drew=no translated=no first_frame_ms=1 pss_kib=0 binds=- offered=-"
	} >$t/then
	{
		echo "RESULT layout=self built=3.19 base=ubuntu id=org.edel.Kept drew=yes translated=yes first_frame_ms=1 pss_kib=1 binds=wl_compositor,xdg_wm_base offered=wl_compositor,wl_seat,xdg_wm_base"
		echo "RESULT layout=self built=3.19 base=ubuntu id=org.edel.Planted drew=no translated=no first_frame_ms=1 pss_kib=0 binds=wl_compositor offered=wl_compositor,wl_seat,xdg_wm_base"
		echo "RESULT layout=self built=3.19 base=ubuntu id=org.edel.Broken drew=no translated=no first_frame_ms=1 pss_kib=0 binds=- offered=-"
	} >$t/now
	judge $t/then $t/now >$t/out && { echo "FAIL: --self-test: a planted app that lost its protocol passed"; exit 1; }
	n=0
	for want in "PASS: org.edel.Kept, built from Alpine 3.19, draws here" \
		"FAIL: org.edel.Planted, built from Alpine 3.19, no longer draws: it needs wp_planted_v1, which this desktop does not offer" \
		"SKIP: org.edel.Broken did not draw in its own time, on Alpine 3.19"; do
		n=$((n + 1))
		grep -qxF "$want" $t/out || { echo "FAIL: --self-test: no line \"$want\" in:"; cat $t/out; exit 1; }
	done
	[ "$(missing wl_compositor,xdg_wm_base -)" = "wl_compositor,xdg_wm_base" ] || { echo "FAIL: --self-test: missing against nothing offered"; exit 1; }
	rm -rf $t
	echo "PASS: oldest.sh made $((n + 1)) checks"
	exit 0
fi

[ "$(id -u)" != 0 ] || { echo "FAIL: run oldest.sh as a person, not root: some apps refuse root, as they would on a machine"; exit 1; }
new=$(sed -n 's/^branch = "v\(.*\)"/\1/p' features/base.toml)
oldest=${EDEL_OLDEST:-${new%.*}.$((${new#*.} - 6))}
bin=${EDEL_BIN:-$PWD/target/debug}
out=$PWD/out/oldest
rm -rf "$out"; mkdir -p "$out"
. ci/alpine-apps/box.sh
APPS=${EDEL_APPS:-$(awk '!/^#/ && $2 !~ /hold/ { print $1 }' ci/alpine-apps/apps.list | paste -sd' ' -)}
r=$out/results.txt
# the apps that branch has, built as it would have built them
have=$(box $oldest "for p in $APPS; do apk search -qx \$p | grep -x \$p || true; done" | paste -sd' ' -)
echo "BRANCH oldest=$oldest apps=$(echo $have | wc -w) of=$(echo $APPS | wc -w) without=$(for p in $APPS; do case " $have " in *" $p "*) ;; *) echo $p ;; esac; done | paste -sd, -)" | tee -a $r
box $oldest "sh /alpine-apps/apps.sh self /out/repo $have" >"$out/list.txt"
grep -E '^(APP|REPO)' "$out/list.txt" >>$r
box $oldest "HOME_DIR=/out/home-then sh /alpine-apps/run-apps.sh /out/repo /out/list.txt" | tee "$out/then.txt" | grep -v '^RESULT' || true
grep '^RESULT ' "$out/then.txt" | sed 's/^RESULT /RESULT then /' >>$r
box $oldest "rm -rf /out/home-then" # 1.1 GB, made by root in the box
# our desktop: the compositor nested in Xvfb, shell-ui started by it
pids=
finish() { for p in $pids; do kill $p 2>/dev/null || true; done; }
trap finish EXIT
Xvfb :77 -screen 0 1280x800x24 -nolisten tcp >"$out/xvfb.log" 2>&1 &
pids="$pids $!"; sleep 1
run=$(mktemp -d); chmod 700 $run
DISPLAY=:77 PATH="$bin:$PATH" LIBGL_ALWAYS_SOFTWARE=1 XDG_RUNTIME_DIR=$run HOME="$out/desktop-home" edel-compositor >"$out/compositor.log" 2>&1 &
pids="$pids $!"
i=0; until grep -q 'listening on wayland-' "$out/compositor.log" 2>/dev/null; do i=$((i + 1)); [ $i -lt 150 ] || { echo "FAIL: our compositor did not start"; cat "$out/compositor.log"; exit 1; }; sleep 0.2; done
socket=$(sed -n 's/^edel-compositor: listening on //p' "$out/compositor.log" | head -1)
OWN_COMPOSITOR=1 XDG_RUNTIME_DIR=$run WAYLAND_DISPLAY=$socket HOME_DIR="$out/home-now" sh ci/alpine-apps/run-apps.sh "$out/repo" "$out/list.txt" | tee "$out/now.txt" | grep -v '^RESULT' || true
grep '^RESULT ' "$out/now.txt" | sed 's/^RESULT /RESULT now /' >>$r
ok=0; judge "$out/then.txt" "$out/now.txt" >"$out/verdict.txt" || ok=1
cat "$out/verdict.txt" >>$r
{
	echo "## The oldest builds on today's desktop (M10.16)"
	echo
	echo "Alpine's own apps built from Alpine $oldest, run on that branch's weston and on our compositor from this commit."
	echo
	echo "| App | Drew in its own time | Drew on ours | German on ours | First frame on ours |"
	echo "|---|---|---|---|---|"
	grep '^RESULT ' "$out/then.txt" | while read -r line; do
		id=$(echo "$line" | sed -n 's/.* id=\([^ ]*\) .*/\1/p'); now=$(grep " id=$id " "$out/now.txt" | head -1)
		g() { echo "$now" | sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
		echo "| $id | $(echo "$line" | sed -n 's/.* drew=\([^ ]*\).*/\1/p') | $(g drew) | $(g translated) | $(g first_frame_ms) ms |"
	done
	echo
	grep '^BRANCH' $r | sed 's/^/    /'
	sed 's/^/    /' "$out/verdict.txt"
} >"$out/summary.md"
cat "$out/summary.md"
[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$out/summary.md" >>"$GITHUB_STEP_SUMMARY"
[ "$(grep -c '^RESULT ' "$out/now.txt")" = "$(grep -c '^RESULT ' "$out/then.txt")" ] || { echo "FAIL: not every app ran on our desktop"; exit 1; }
[ $ok = 0 ] || { echo "FAIL: an old build no longer draws on today's desktop (above)"; exit 1; }
echo "PASS: every old build that drew in its own time draws on today's desktop"
