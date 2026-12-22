#!/bin/sh
# sh ci/alpine-apps/build.sh (M10.12, the workflow "Alpine's own apps"): builds every app of
# apps.list not marked hold as a Flatpak carrying its own libraries (apps.sh's self layout), from
# the Alpine branch features/base.toml names, into one signed repository, out/alpine-apps/repo
# (sign.sh, with EDEL_APPS_KEY's file when it is given, else a throwaway key), then installs every
# app from it with its signatures checked, on an Alpine machine of the same branch, and runs each
# in German (run-apps.sh). Fails when an app does not build, draw, read its own translation where it
# has one, show in the app menu, or carry the certificates secure connections are checked with, or
# when one has no entry in the repository's catalog, which stores and Settings read. Writes out/alpine-apps/results.txt and summary.md (and the run's summary in CI).
# Then takes two apps with their data from Flathub's build to ours and back (switch.sh, M10.13).
# With EDEL_APPS_FROM, the published repository's address, its history is fetched first (its
# signatures checked against the key's public part), so each app's new build follows the one people
# have and the build before stays for undo (sign.sh keeps one); the workflow "Publish Alpine's own
# apps" publishes the result, from alimardon123/edel-apps (Alimardon's choice of 2026-12-22).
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
if [ -n "${EDEL_APPS_FROM:-}" ]; then
	[ -n "$key" ] || { echo "FAIL: EDEL_APPS_FROM needs EDEL_APPS_KEY: the published history is checked with the key"; exit 1; }
	# refs-before: each ref and its commit as published, for archive.sh
	: >"$out/refs-before"
	# only a site that serves nothing yet starts a new history: any other failure stops here
	code=$(curl -sS -o /dev/null -w '%{http_code}' "${EDEL_APPS_FROM%/}/config") || code=none
	if [ "$code" = 200 ]; then
		box $new "apk add -q ostree gnupg && gpg -q --batch --import $key && gpg --export >/tmp/key.gpg && ostree --repo=/out/repo init --mode=archive-z2 && ostree --repo=/out/repo remote add --gpg-import=/tmp/key.gpg live ${EDEL_APPS_FROM%/}/ && ostree --repo=/out/repo pull --mirror --depth=1 live && ostree --repo=/out/repo remote delete live && for x in \$(ostree --repo=/out/repo refs); do echo \$x \$(ostree --repo=/out/repo rev-parse \$x); done >/out/refs-before && echo FETCHED refs=\$(wc -l </out/refs-before)" | tee -a $r
	elif [ "$code" = 404 ]; then echo "FETCHED refs=0 (nothing published yet at $EDEL_APPS_FROM)" | tee -a $r
	else echo "FAIL: the published repository at $EDEL_APPS_FROM answered $code"; exit 1; fi
fi
box $new "sh /alpine-apps/apps.sh self /out/repo $APPS" >"$out/list.txt"
grep -E '^(RUNTIME|APP|REPO)' "$out/list.txt" >>$r
box $new "sh /alpine-apps/sign.sh /out/repo $key" | tee -a $r
[ -z "${EDEL_APPS_FROM:-}" ] || box $new "apk add -q flatpak ostree gnupg && sh /alpine-apps/archive.sh /out/repo /out/refs-before /out/list.txt /out/archive $key" | tee -a $r
rm -f "$out/key.asc"
box $new "GPG_KEY=/out/repo.gpg sh /alpine-apps/run-apps.sh /out/repo /out/list.txt" | tee -a $r | grep -v '^RESULT' || true
good='menu=yes certs=yes .*drew=yes translated=\(yes\|none\)'
ok=$(grep '^RESULT ' $r | grep -c "$good" || true)
bad=$(grep '^RESULT ' $r | grep -v "$good" | sed 's/.* id=\([^ ]*\) .*/\1/' | paste -sd' ' -)
{
	echo "## Alpine's own apps (M10.12)"
	echo
	echo "Built from Alpine $new, each app carrying its own libraries; $(sed -n 's/^SIGNED key=\([^ ]*\).*/signed with the \1 key/p' $r); installed with its signatures checked and run in German."
	echo
	echo "| App | Packages | Install | Disk added | Drew | Own German | In the app menu | First frame | Memory |"
	echo "|---|---|---|---|---|---|---|---|---|"
	grep '^RESULT ' $r | while read -r line; do
		f() { echo "$line" | sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
		id=$(f id); pk=$(grep "^APP .* id=$id " $r | sed -n 's/.* packages=\([0-9]*\).*/\1/p')
		echo "| $id | $pk | $(f install_ms) ms | $(($(f added_kib) / 1024)) MB | $(f drew) | $(f translated) | $(f menu) | $(f first_frame_ms) ms | $(($(f pss_kib) / 1024)) MB |"
	done
	echo
	echo "$ok of $n apps drew, read their own German, show in the app menu and carry the certificates secure connections need. Download for all: $(($(sed -n 's/^REPO .*objects_kib=\([0-9]*\)/\1/p' $r) / 1024)) MB."
	grep -E '^(INSTALLED|WESTON)' $r | sed 's/^/    /'
} >"$out/summary.md"
cat "$out/summary.md"
[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$out/summary.md" >>"$GITHUB_STEP_SUMMARY"
[ "$(grep -c '^APP .* id=none' $r || true)" = 0 ] || { echo "FAIL: an app has no desktop file to name it: $(grep '^APP .* id=none' $r | sed 's/.* package=\([^ ]*\).*/\1/' | paste -sd' ' -)"; exit 1; }
! grep '^NOTE ' "$out/list.txt" || { echo "FAIL: the apps above have no catalog entry"; exit 1; }
[ "$ok" = "$n" ] || { echo "FAIL: $((n - ok)) of $n apps did not draw, read their own German, show in the app menu or carry the certificates: $bad"; exit 1; }
# only a whole build: a run of a few chosen apps may not hold the two
if [ -z "${EDEL_APPS:-}" ]; then
	box $new "sh /alpine-apps/switch.sh /out/repo /out/repo.gpg" | grep -E '^(SWITCH|FAIL|PASS)' | tee -a $r
	grep -q "^PASS: every app moved" $r || { echo "FAIL: an app lost something between Flathub's build and ours"; exit 1; }
fi
echo "PASS: $n of $n apps built, signed, installed, shown in the app menu and drew in German"
