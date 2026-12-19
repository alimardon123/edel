#!/bin/sh
# sh ci/runtime-spike/other-hosts.sh (the native Alpine apps tests, Alimardon's ask of 2026-12-19): do
# Alpine's own apps, each carrying its own libraries (apps.sh's self layout), run the same on a machine
# of another base? The 20 apps of apps.list are built once on the branch features/base.toml names, then
# installed and run in German (run-apps.sh) on Alpine, Debian and Fedora, each with its own Flatpak,
# compositor and graphics from its own packages. Passes for a machine when the apps that draw on Alpine
# draw there too. Writes every line to out/other-hosts/results.txt and the verdicts to summary.md (and
# the run's summary in CI). Fails only when a machine's run could not end.
set -eu
cd "$(dirname "$0")/../.."
new=$(sed -n 's/^branch = "v\(.*\)"/\1/p' features/base.toml)
out=$PWD/out/other-hosts
rm -rf "$out"; mkdir -p "$out"
. ci/runtime-spike/box.sh
APPS=$(awk '!/^#/ { print $1 }' ci/runtime-spike/apps.list | paste -sd' ' -)
HOSTS="$new debian:trixie fedora:latest"
r=$out/results.txt
box $new "sh /scripts/apps.sh self /out/repo $APPS" >"$out/list.txt"
grep -E '^(RUNTIME|APP|REPO)' "$out/list.txt" >>$r
for h in $HOSTS; do
	n=$(echo $h | tr : -)
	box $h "HOME_DIR=/out/home-$n sh /scripts/run-apps.sh /out/repo /out/list.txt" | tee -a $r | grep -v '^RESULT' || true
done
{
	echo "## Alpine's own apps on other bases"
	echo
	echo "Built once on Alpine $new, each app carrying its own libraries; run on each machine with its own Flatpak and graphics."
	echo
	echo "| Machine | Drew | Drew in German | Disk for all | Verdict |"
	echo "|---|---|---|---|---|"
	ref=$(grep "^RESULT layout=self .* base=$new " $r | grep 'drew=yes' | sed 's/.* id=\([^ ]*\).*/\1/' | sort)
	for b in $(grep '^INSTALLED' $r | sed 's/.*base=\([^ ]*\).*/\1/'); do
		d=$(grep "^RESULT layout=self .* base=$b " $r | grep -c 'drew=yes' || true)
		g=$(grep "^RESULT layout=self .* base=$b " $r | grep -c 'drew=yes translated=\(yes\|none\)' || true)
		here=$(grep "^RESULT layout=self .* base=$b " $r | grep 'drew=yes' | sed 's/.* id=\([^ ]*\).*/\1/' | sort)
		miss=$(echo "$ref" | grep -vxF "$here" | paste -sd' ' - || true)
		disk=$(sed -n "s/^INSTALLED base=$b disk_kib=\([0-9]*\)/\1/p" $r)
		echo "| $b | $d of 20 | $g of 20 | $((disk / 1024)) MB | $([ -z "$miss" ] && echo "passes" || echo "fails: $miss") |"
	done
	echo
	echo "| App | Machine | Install | Disk added | Drew | Own German | First frame | Memory |"
	echo "|---|---|---|---|---|---|---|---|"
	grep '^RESULT layout=self ' $r | while read -r line; do
		f() { echo "$line" | sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
		echo "| $(f id) | $(f base) | $(f install_ms) ms | $(($(f added_kib) / 1024)) MB | $(f drew) | $(f translated) | $(f first_frame_ms) ms | $(($(f pss_kib) / 1024)) MB |"
	done
	echo
	grep -E '^(INSTALLED|REPO|WESTON)' $r | sed 's/^/    /'
} >"$out/summary.md"
cat "$out/summary.md"
[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$out/summary.md" >>"$GITHUB_STEP_SUMMARY"
# every machine ran every app
[ "$(grep -c '^RESULT layout=self ' $r)" = 60 ] || { echo "FAIL: a machine's run did not end"; exit 1; }
