#!/bin/sh
# sh ci/alpine-apps/build.sh (M10.12, the workflow "Alpine's own apps"): builds every app of
# apps.list not marked hold as a Flatpak carrying its own libraries (apps.sh's self layout), from
# the Alpine branch features/base.toml names, into one signed repository, out/alpine-apps/repo
# (sign.sh, with EDEL_APPS_KEY's file when it is given, else a throwaway key), then installs every
# app from it with its signatures checked, on an Alpine machine of the same branch, and runs each
# in German (run-apps.sh). Fails when an app does not build, draw or read its own translation where
# it has one. Writes out/alpine-apps/results.txt and summary.md (and the run's summary in CI).
# Nothing is published: that waits for Alimardon's words.
set -eu
cd "$(dirname "$0")/../.."
new=$(sed -n 's/^branch = "v\(.*\)"/\1/p' features/base.toml)
out=$PWD/out/alpine-apps
rm -rf "$out"; mkdir -p "$out"
. ci/alpine-apps/box.sh
APPS=${EDEL_APPS:-$(awk '!/^#/ && $2 !~ /hold/ { print $1 }' ci/alpine-apps/apps.list | paste -sd' ' -)}
n=$(echo $APPS | wc -w)
r=$out/results.txt
key=; if [ -n "${EDEL_APPS_KEY:-}" ]; then cp "$EDEL_APPS_KEY" "$out/key.asc"; key=/out/key.asc; fi
box $new "sh /alpine-apps/apps.sh self /out/repo $APPS" >"$out/list.txt"
grep -E '^(RUNTIME|APP|REPO)' "$out/list.txt" >>$r
box $new "sh /alpine-apps/sign.sh /out/repo $key" | tee -a $r
rm -f "$out/key.asc"
box $new "GPG_KEY=/out/repo.gpg sh /alpine-apps/run-apps.sh /out/repo /out/list.txt" | tee -a $r | grep -v '^RESULT' || true
ok=$(grep '^RESULT ' $r | grep -c 'drew=yes translated=\(yes\|none\)' || true)
bad=$(grep '^RESULT ' $r | grep -v 'drew=yes translated=\(yes\|none\)' | sed 's/.* id=\([^ ]*\) .*/\1/' | paste -sd' ' -)
{
	echo "## Alpine's own apps (M10.12)"
	echo
	echo "Built from Alpine $new, each app carrying its own libraries; $(sed -n 's/^SIGNED key=\([^ ]*\).*/signed with the \1 key/p' $r); installed with its signatures checked and run in German."
	echo
	echo "| App | Packages | Install | Disk added | Drew | Own German | First frame | Memory |"
	echo "|---|---|---|---|---|---|---|---|"
	grep '^RESULT ' $r | while read -r line; do
		f() { echo "$line" | sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
		id=$(f id); pk=$(grep "^APP .* id=$id " $r | sed -n 's/.* packages=\([0-9]*\).*/\1/p')
		echo "| $id | $pk | $(f install_ms) ms | $(($(f added_kib) / 1024)) MB | $(f drew) | $(f translated) | $(f first_frame_ms) ms | $(($(f pss_kib) / 1024)) MB |"
	done
	echo
	echo "$ok of $n apps drew and read their own German. Download for all: $(($(sed -n 's/^REPO .*objects_kib=\([0-9]*\)/\1/p' $r) / 1024)) MB."
	grep -E '^(INSTALLED|WESTON)' $r | sed 's/^/    /'
} >"$out/summary.md"
cat "$out/summary.md"
[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$out/summary.md" >>"$GITHUB_STEP_SUMMARY"
[ "$(grep -c '^APP .* id=none' $r || true)" = 0 ] || { echo "FAIL: an app has no desktop file to name it: $(grep '^APP .* id=none' $r | sed 's/.* package=\([^ ]*\).*/\1/' | paste -sd' ' -)"; exit 1; }
[ "$ok" = "$n" ] || { echo "FAIL: $((n - ok)) of $n apps did not draw or read their own German: $bad"; exit 1; }
echo "PASS: $n of $n apps built, signed, installed and drew in German"
