#!/bin/sh
# sh ci/runtime-spike/other-hosts.sh (the native Alpine apps tests, Alimardon's ask of 2026-12-19): do
# Alpine's own apps, each carrying its own libraries (apps.sh's self layout), run the same on a machine
# of another base? The 20 apps of apps.list are built once on the branch features/base.toml names, then
# installed and run in German (run-apps.sh) on Alpine, Debian and Fedora, each with its own Flatpak,
# compositor and graphics from its own packages, and on two older Alpine branches (a new app on an older
# machine). Passes for a machine when the apps that draw on Alpine draw there too. Then a move: one
# Alpine machine installs the apps and each writes into its data folder, the whole home (apps, their
# store and their data) is copied to a Debian machine, and each app must run there on its data,
# with nothing fetched again. Writes every line to out/other-hosts/results.txt and the verdicts to summary.md (and
# the run's summary in CI). Fails only when a machine's run could not end.
set -eu
cd "$(dirname "$0")/../.."
new=$(sed -n 's/^branch = "v\(.*\)"/\1/p' features/base.toml)
out=$PWD/out/other-hosts
rm -rf "$out"; mkdir -p "$out"
. ci/alpine-apps/box.sh
APPS=${EDEL_SPIKE_APPS:-$(awk '!/^#/ { print $1 }' ci/alpine-apps/apps.list | paste -sd' ' -)}
n_apps=$(echo $APPS | wc -w)
HOSTS="$new debian:trixie fedora:latest ${new%.*}.$((${new#*.} - 6)) ${new%.*}.$((${new#*.} - 3))"
r=$out/results.txt
box $new "sh /alpine-apps/apps.sh self /out/repo $APPS" >"$out/list.txt"
grep -E '^(RUNTIME|APP|REPO)' "$out/list.txt" >>$r
for h in $HOSTS; do
	n=$(echo $h | tr : -)
	box $h "HOME_DIR=/out/home-$n sh /alpine-apps/run-apps.sh /out/repo /out/list.txt" | tee -a $r | grep -v '^RESULT' || true
done
# the move: installed and used on Alpine, copied whole to Debian, run there
box $new "HOME_DIR=/out/home-from KEEP=1 sh /alpine-apps/run-apps.sh /out/repo /out/list.txt" | sed 's/^RESULT layout/RESULT before-move layout/; s/^INSTALLED/INSTALLED before-move/' | tee -a $r | grep -v '^RESULT' || true
box $new "cp -a /out/home-from /out/home-to"
box debian:trixie "HOME_DIR=/out/home-to KEEP=1 sh /alpine-apps/run-apps.sh /out/repo /out/list.txt" | sed 's/^RESULT layout/RESULT moved layout/; s/^INSTALLED/INSTALLED moved/' | tee -a $r | grep -v '^RESULT' || true
{
	echo "## Alpine's own apps on other bases"
	echo
	echo "Built once on Alpine $new, each app carrying its own libraries; run on each machine with its own Flatpak and graphics."
	echo
	echo "| Machine | Drew | Drew in German | Disk for all | Verdict |"
	echo "|---|---|---|---|---|"
	ref=$(grep "^RESULT layout=self .* base=$new " $r | grep 'drew=yes' | sed 's/.* id=\([^ ]*\).*/\1/' | sort)
	for b in $(grep '^INSTALLED base=' $r | sed 's/.*base=\([^ ]*\).*/\1/'); do
		d=$(grep "^RESULT layout=self .* base=$b " $r | grep -c 'drew=yes' || true)
		g=$(grep "^RESULT layout=self .* base=$b " $r | grep -c 'drew=yes translated=\(yes\|none\)' || true)
		here=$(grep "^RESULT layout=self .* base=$b " $r | grep 'drew=yes' | sed 's/.* id=\([^ ]*\).*/\1/' | sort)
		miss=$(echo "$ref" | grep -vxF "$here" | paste -sd' ' - || true)
		disk=$(sed -n "s/^INSTALLED base=$b disk_kib=\([0-9]*\)/\1/p" $r)
		echo "| $b | $d of $n_apps | $g of $n_apps | $((disk / 1024)) MB | $([ -z "$miss" ] && echo "passes" || echo "fails: $miss") |"
	done
	mv=$(grep -c '^RESULT moved ' $r || true); md=$(grep '^RESULT moved ' $r | grep -c 'drew=yes' || true)
	mk=$(grep '^RESULT moved ' $r | grep -c 'kept=yes' || true); mf=$(grep '^RESULT moved ' $r | sed -n 's/.* added_kib=\(-*[0-9]*\) .*/\1/p' | awk '$1 < 1024' | wc -l)
	echo
	echo "| Move from Alpine $new to Debian 13, the home copied whole | Result | Verdict |"
	echo "|---|---|---|"
	echo "| apps that found their data again | $mk of $mv | $([ "$mk" = "$n_apps" ] && echo passes || echo fails) |"
	echo "| apps that needed nothing fetched again (under 1 MB added) | $mf of $mv | $([ "$mf" = "$n_apps" ] && echo passes || echo fails) |"
	echo "| apps that drew after the move | $md of $mv (on Alpine before: $(grep '^RESULT before-move ' $r | grep -c 'drew=yes' || true)) | |"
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
# every machine ran every app, and the move ended
[ "$(grep -c '^RESULT layout=self ' $r)" = $((n_apps * 5)) ] && [ "$(grep -c '^RESULT moved ' $r)" = $n_apps ] || { echo "FAIL: a machine's run did not end"; exit 1; }
