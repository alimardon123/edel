#!/bin/sh
# sh ci/runtime-spike/alpine-apps.sh (the native Alpine apps tests, Alimardon's choice of 2026-12-18,
# /mnt/project-files/reviews/2026-12-18-native-alpine-apps.md): the three tests that decide whether
# Alpine's own small apps can be Edel OS's default apps, as Flatpaks rebuilt from Alpine's newest
# branch and never patched by us. In Docker, on the branch features/base.toml names:
#   layout    the 20 Alpine apps of apps.list (GTK 4, GTK 3, Qt and phone apps) built three ways (apps.sh): moved to /app,
#             unmoved in one runtime with a stub each, or each carrying its own libraries; each run in German (run-apps.sh). Passes
#             for a layout when 18 of 20 draw and read their own translation
#   crossing  apps.list's five marked cross, each carrying its own libraries, built from the branch two before, then the one before, then this one, into
#             one repository, the same machine updating them each time with their data kept,
#             then one taken back to its previous build alone, as Settings' undo does
#   lag       Alpine's security database: fixes the newest branch lacks for the set (lag.sh)
# Writes every line to out/alpine-apps/results.txt and the verdicts to summary.md (and the run's
# summary in CI). Fails only when a test could not run; a verdict is a result, not a failure.
set -eu
cd "$(dirname "$0")/../.."
new=$(sed -n 's/^branch = "v\(.*\)"/\1/p' features/base.toml)
mid=${new%.*}.$((${new#*.} - 1)); old=${new%.*}.$((${new#*.} - 2)); oldest=${new%.*}.$((${new#*.} - 6))
out=$PWD/out/alpine-apps
rm -rf "$out"; mkdir -p "$out"
. ci/runtime-spike/box.sh
APPS=$(awk '!/^#/ { print $1 }' ci/runtime-spike/apps.list | paste -sd' ' -)
CROSS=$(awk '$2 == "cross" { print $1 }' ci/runtime-spike/apps.list | paste -sd' ' -)
r=$out/results.txt
for l in app usr self; do
	box $new "sh /scripts/apps.sh $l /out/repo-$l $APPS" | tee "$out/list-$l.txt" | grep -E '^(RUNTIME|APP|REPO)' >>$r
	box $new "sh /scripts/run-apps.sh /out/repo-$l /out/list-$l.txt" | tee -a $r | grep -v '^RESULT' || true
done
for b in $old $mid $new; do
	box $b "sh /scripts/apps.sh self /out/repo-cross $CROSS" | sed 's/^/CROSS /' | tee "$out/list-cross-$b.txt" | grep -E '^CROSS (RUNTIME|APP|REPO)' >>$r
	sed -i 's/^CROSS //' "$out/list-cross-$b.txt"
	undo=; [ $b = $new ] && undo=$(sed -n 's/^APP .* id=\([^ ]*\) .*/\1/p' "$out/list-cross-$b.txt" | head -1)
	box $new "HOME_DIR=/out/home-cross KEEP=1 UNDO=$undo sh /scripts/run-apps.sh /out/repo-cross /out/list-cross-$b.txt" | sed 's/^RESULT layout/RESULT crossing layout/; s/^KEPT/KEPT crossing/' | tee -a $r | grep -v '^\(RESULT\|KEPT\)' || true
done
box $new "sh /scripts/lag.sh $oldest $APPS" | tee -a $r | grep -v '^GAP' || true
{
	echo "## Native Alpine apps: the three deciding tests"
	echo
	echo "Alpine $new, $(grep -c '^APP layout=app' $r) apps; pass marks set before the run."
	echo
	echo "| Test | Result | Pass mark | Verdict |"
	echo "|---|---|---|---|"
	for l in app usr self; do
		n=$(grep "^RESULT layout=$l " $r | grep -c 'drew=yes translated=\(yes\|none\)' || true)
		d=$(grep "^RESULT layout=$l " $r | grep -c 'drew=yes' || true)
		v=fails; [ $n -ge 18 ] && v=passes
		dl=$(sed -n "s/^REPO layout=$l .*objects_kib=\([0-9]*\)/\1/p" $r)
		echo "| layout $l | $d of 20 drew, $n of 20 drew and read their own German; $((dl / 1024)) MB to download for all | 18 of 20 | $v |"
	done
	c=$(grep '^RESULT crossing' $r | grep -c 'drew=yes' || true); k=$(grep '^RESULT crossing' $r | grep -c 'kept=yes' || true)
	echo "| crossing $old to $mid to $new | $c of 15 runs drew, $k of 10 found their data again | 15 and 10, no hand edit between branches | $([ $c = 15 ] && [ $k = 10 ] && echo passes || echo fails) |"
	u=$(grep '^RESULT undo' $r | head -1)
	echo "| undo one app after the crossing | $(echo "$u" | sed -n 's/.* id=\([^ ]*\) back=\([^ ]*\) others_changed=\([0-9]*\) drew=\([^ ]*\).*/\1 back: \2, other apps changed: \3, drew: \4/p') | back, 0 others, drew | $(echo "$u" | grep -q 'back=yes others_changed=0 drew=yes' && echo passes || echo fails) |"
	g=$(sed -n 's/^LAG .*kind=today gaps=\([0-9]*\).*/\1/p' $r)
	echo "| lag today (v$new against edge) | ${g:-?} fixes edge has that v$new lacks | 0, or each listed with a reason | $([ "${g:-1}" = 0 ] && echo passes || echo "see GAP lines") |"
	grep '^LAG .*kind=bound' $r | sed 's/^LAG branch=\([^ ]*\) against=\([^ ]*\) kind=bound gaps=\([0-9]*\).*/| lag, upper bound (\1 against \2) | \3 | (secdb has no dates) | |/'
	echo
	echo "| App | Layout | Packages | Install | Disk added | Drew | Own German | First frame | Memory |"
	echo "|---|---|---|---|---|---|---|---|---|"
	grep '^RESULT layout=' $r | while read -r line; do
		f() { echo "$line" | sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
		l=$(f layout); id=$(f id); pk=$(grep "^APP layout=$l .* id=$id " $r | sed -n 's/.* packages=\([0-9]*\).*/\1/p')
		echo "| $id | $l | $pk | $(f install_ms) ms | $(($(f added_kib) / 1024)) MB | $(f drew) | $(f translated) | $(f first_frame_ms) ms | $(($(f pss_kib) / 1024)) MB |"
	done
	echo
	grep -E '^(INSTALLED|KEPT|SET|REPO)' $r | sed 's/^/    /'
} >"$out/summary.md"
cat "$out/summary.md"
[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$out/summary.md" >>"$GITHUB_STEP_SUMMARY"
# every test ran: 60 layout runs, 15 crossing runs and today's lag
[ "$(grep -c '^RESULT layout=' $r)" = 60 ] && [ "$(grep -c '^RESULT crossing' $r)" = 15 ] && grep -q '^LAG .*kind=today' $r || { echo "FAIL: a test did not run to its end"; exit 1; }
