#!/bin/sh
# sh ci/alpine-apps/build.sh (M10.12, the workflow "Alpine's own apps"): builds every app of
# apps.list not marked hold as a Flatpak carrying its own libraries (apps.sh's self layout), from
# the Alpine branch features/base.toml names, into one signed repository, out/alpine-apps/repo
# (sign.sh, with EDEL_APPS_KEY's file when it is given, else a throwaway key), then installs every
# app from it with its signatures checked, on an Alpine machine of the same branch, and runs each
# in German (run-apps.sh). Fails when an app does not build, draw, read its own translation where it
# has one, show in the app menu, or carry the certificates secure connections are checked with, or
# when one has no entry in the repository's catalog, which stores and Settings read. Writes out/alpine-apps/results.txt and summary.md (and the run's summary in CI).
# Each app built anew must also draw on machines of other bases and from a copied home (hosts.sh), and go
# from the build before to this one and back with its data (month.sh, M10.15).
# Then takes two apps with their data from Flathub's build to ours and back (switch.sh, M10.13),
# and a machine's default apps with the tool itself (defaults.sh).
# With EDEL_APPS_FROM, the published repository's address, its history is fetched first (its
# signatures checked against the key's public part), so each app's new build follows the one people
# have and the build before stays for undo (sign.sh keeps one); an app that fails is held back at the
# build people have (hold.sh, M10.15) while the others publish; the workflow "Publish Alpine's own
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
	# machines trust the key in the remote file the apps feature gives them alone (EDEL_APPS_PUB names
	# another key's file, for a trial), so nothing is built to publish with any other
	trusted=${EDEL_APPS_PUB:-$out/trusted.gpg}
	sed -n 's/^GPGKey=//p' features/apps$(. ci/names.sh; echo "$own_apps_repo_file") | base64 -d >"$out/trusted.gpg"
	fpr() { GNUPGHOME=$(mktemp -d) gpg --batch --show-keys --with-colons "$1" 2>/dev/null | sed -n 's/^fpr:*\([0-9A-F]*\):.*/\1/p' | head -1; }
	have=$(fpr "$EDEL_APPS_KEY") want=$(fpr "$trusted")
	[ -n "$want" ] && [ "$have" = "$want" ] || { echo "FAIL: EDEL_APPS_KEY is the key ${have:-(unreadable)}, but machines trust ${want:-(unreadable)}"; exit 1; }
	# refs-before: each ref and its commit as published, for archive.sh
	: >"$out/refs-before"
	# only a site that serves nothing yet starts a new history: any other failure stops here
	code=$(curl -sS -o /dev/null -w '%{http_code}' "${EDEL_APPS_FROM%/}/config") || code=none
	if [ "$code" = 200 ]; then
		box $new "apk add -q ostree gnupg && gpg -q --batch --import $key && gpg --export >/tmp/key.gpg && ostree --repo=/out/repo init --mode=archive-z2 && ostree --repo=/out/repo remote add --gpg-import=/tmp/key.gpg live ${EDEL_APPS_FROM%/}/ && ostree --repo=/out/repo pull --mirror --depth=1 live && ostree --repo=/out/repo remote delete live && for x in \$(ostree --repo=/out/repo refs); do echo \$x \$(ostree --repo=/out/repo rev-parse \$x); done >/out/refs-before && echo FETCHED refs=\$(wc -l </out/refs-before)" | tee -a $r
	elif [ "$code" = 404 ]; then echo "FETCHED refs=0 (nothing published yet at $EDEL_APPS_FROM)" | tee -a $r
	else echo "FAIL: the published repository at $EDEL_APPS_FROM answered $code"; exit 1; fi
fi
# the packages Alpine builds in a way an app cannot use, built our way (packages/, by ci/packages.sh); where Alpine's
# has passed ours, ours still builds and the run says to bring it up
case " $APPS " in *" bazaar "*|*" nemo "*)
	box $new "export DISTFILES_MIRROR=https://distfiles.alpinelinux.org/distfiles/v$new; apk add -q curl && mkdir -p /tmp/w/features && cp -r /alpine-apps/packages /tmp/w/ && cp /src/features/base.toml /tmp/w/features/ && cd /tmp/w && sh /src/ci/packages.sh && cp -r out/packages/packages /out/ours && echo $new >/out/ours/branch" >"$out/packages.log" 2>&1 || { grep 'ERROR\|FAILED' "$out/packages.log"; tail -40 "$out/packages.log"; exit 1; }
	for p in ci/alpine-apps/packages/*/APKBUILD; do
		pkg=$(sed -n 's/^pkgname=//p' $p) ver=$(sed -n 's/^pkgver=//p' $p)
		theirs=$(box $new "apk search -x $pkg" | sed "s/^$pkg-//")
		[ "$ver-r99" = "$(printf '%s\n' "$ver-r99" "$theirs" | sort -V | tail -1)" ] || echo "::warning title=Alpine has a newer $pkg::Alpine's $pkg $theirs has passed our $ver in ci/alpine-apps/packages/$pkg: bring ours up to it" | tee -a $r
	done
	;;
esac
# with nothing published to build on, each app gets a build before this one, for month.sh
box $new "$([ -n "${EDEL_APPS_FROM:-}" ] || echo BEFORE=1) sh /alpine-apps/apps.sh self /out/repo $APPS" >"$out/list.txt"
grep -E '^(RUNTIME|APP|REPO)' "$out/list.txt" >>$r
box $new "apk add -q cargo build-base && cargo build -q --locked -p edel --bin edel --manifest-path /src/Cargo.toml --target-dir /out/tool" || { echo "FAIL: edel did not build on Alpine $new"; exit 1; }
# the default app installed first, from the feature's list; its libraries are packed (pack.sh), and the
# desktop's packages are the slot's and the desktop add-on's, by the image's own plan
first=$(sed -n 's/^flatpak_own = \["\([^"]*\)".*/\1/p' features/apps.toml)
box $new "apk add -q libgcc && cd /src && /out/tool/debug/edel image build images/edel.toml --plan | sed -n 's/^+ apk --root [^ ]*\/\(edel-x86_64\|addons\/desktop\)\/rootfs .* add //p' >/out/system-packages"
# seed: which files of its libraries the desktop holds too, so a machine copies those from itself (M10.37)
seed() { box $new "sh /alpine-apps/seed.sh /out/repo $first /out/system-packages" >"$out/seed.txt" 2>&1 || { tail -5 "$out/seed.txt"; echo "FAIL: nothing says which of $first's files the desktop holds too"; exit 1; }; grep '^SEED' "$out/seed.txt" | tee -a $r; }
apps=${EDEL_APPS:-bazaar}; [ -n "${apps##*bazaar*}" ] || seed
box $new "sh /alpine-apps/sign.sh /out/repo '$key' ${EDEL_APPS_FROM:+keep}" | tee -a $r
# the key is not there while the apps run
rm -f "$out/key.asc"
box $new "HOME_DIR=/out/home KEEP=1 GPG_KEY=/out/repo.gpg sh /alpine-apps/run-apps.sh /out/repo /out/list.txt" | tee -a $r | grep -v '^RESULT' || true
# the apps this run built anew, on other machines (hosts.sh), then updated from the build before and
# taken back to it by this commit's own tool (month.sh, M10.15); one whose packages did not change is
# the build people have, tested when it was new
: >>"$out/refs-before"
box $new "apk add -q ostree && . /alpine-apps/common.sh && for x in \$(ostree --repo=/out/repo refs); do echo \$x \$(ostree --repo=/out/repo rev-parse \$x); done >/tmp/after && changed /out/refs-before /tmp/after" >"$out/changed.txt"
grep '^APP .* id=' "$out/list.txt" | while read -r line; do
	id=$(echo "$line" | sed 's/.* id=\([^ ]*\) .*/\1/'); ! grep -qxF "$id" "$out/changed.txt" || echo "$line"
done >"$out/new.txt"
echo "CHANGED apps=$(wc -l <"$out/new.txt")" | tee -a $r
moved=
if [ -s "$out/new.txt" ]; then
	sh ci/alpine-apps/hosts.sh "$out" "$new" new.txt | tee -a $r
	box $new "sh /alpine-apps/month.sh /out/repo /out/tool/debug/edel /out/new.txt" >"$out/month.log" 2>&1 || true
	grep '^MONTH ' "$out/month.log" | tee -a $r
	[ "$(grep -c '^MONTH ' "$out/month.log")" = "$(wc -l <"$out/new.txt")" ] || { tail -40 "$out/month.log"; echo "FAIL: not every app was taken to this month's build and back"; exit 1; }
	moved=$({ sed -n 's/^MONTH id=\([^ ]*\) .*ok=no$/\1/p' "$out/month.log"; sed -n 's/^BAD id=\([^ ]*\) .*/\1/p' "$out/hosts-judged.txt"; } | sort -u | paste -sd' ' -)
	# a machine that ran nothing says nothing about the apps: a month's fixes do not wait for its mirrors
	for m in $(sed -n 's/^LOST machine=//p' "$out/hosts-judged.txt"); do
		[ -n "${EDEL_APPS_FROM:-}" ] || { echo "FAIL: no app ran on the machine $m"; exit 1; }
		echo "::warning title=A machine ran no app::The apps were not tested on $m: its run ended before the first app"
	done
fi
# the store installs, updates and removes an app from inside its own sandbox (Mousepad, so both are needed)
store=
if echo " $APPS " | grep " bazaar " | grep -q " mousepad "; then
	box $new "sh /alpine-apps/store.sh /out/repo" | tee "$out/store.txt" | grep -E '^(STORE|PASS|FAIL)' | tee -a $r
	grep -q '^PASS: the store' "$out/store.txt" || store=io.github.kolunmi.Bazaar
fi
# an app without a catalog entry is one people cannot find
nocat=$(sed -n 's/^NOTE id=\([^ ]*\) .*/\1/p' "$out/list.txt")
good='menu=yes certs=yes fonts=yes .*drew=yes translated=\(yes\|none\)'
bad=$(grep '^APP .* id=' $r | sed 's/.* id=\([^ ]*\) .*/\1/' | while read -r id; do
	case " $moved " in *" $id "*) echo $id; continue ;; esac
	[ "$id" != "$store" ] && grep "^RESULT .* id=$id " $r | grep -q "$good" && ! echo "$nocat" | grep -qxF "$id" || echo $id
done | paste -sd' ' -)
ok=$((n - $(echo $bad | wc -w)))
# to publish, an app that failed keeps the build people have (M10.15), unless half of them failed:
# then the fault is ours or the branch's, and nothing is published
hold=; [ -z "${EDEL_APPS_FROM:-}" ] || [ $((ok * 2)) -le "$n" ] || hold=yes
if [ -n "$hold" ]; then
	cp "$EDEL_APPS_KEY" "$out/key.asc"
	[ -z "$bad" ] || box $new "apk add -q ostree && sh /alpine-apps/hold.sh /out/repo /out/refs-before $bad" | tee -a $r
	[ -z "$bad" ] || seed
	# the first and the other default apps, in the list's order
	box $new "sh /alpine-apps/pack.sh /out/repo $(sed -n 's/^flatpak_own = \[\(.*\)\].*/\1/p' features/apps.toml | tr -d '",')" | tee -a $r
	grep -q '^PACKED' $r || { echo "FAIL: $first is not packed, so a new machine would ask the site for thousands of files"; exit 1; }
	box $new "sh /alpine-apps/sign.sh /out/repo $key && apk add -q flatpak ostree gnupg && sh /alpine-apps/archive.sh /out/repo /out/refs-before /out/list.txt /out/archive $key" | tee -a $r
	# an archive that stopped half way listed versions nobody kept (2026-12-23 to 2027-01-01)
	grep -q '^ARCHIVED' $r || { echo "FAIL: this run's builds are not in the history archive"; exit 1; }
	rm -f "$out/key.asc"
	# the containers wrote it as root; publish.sh, on the host, adds its files to it
	box $new "chown -R $(id -u):$(id -g) /out/repo"
fi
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
	echo "$ok of $n apps drew, read their own German, show in the app menu and carry the certificates secure connections need and their font list ready made. Download for all: $(($(sed -n 's/^REPO .*objects_kib=\([0-9]*\)/\1/p' $r) / 1024)) MB."
	if [ -n "$hold" ] && [ -n "$bad" ]; then echo; echo "Held back, so people keep the build they have: $bad"; fi
	echo; echo "Of $(wc -l <"$out/new.txt") apps built anew, on Alpine six branches before, Fedora and, from a copied home, Debian: $(grep -c '^BAD ' "$out/hosts-judged.txt" 2>/dev/null || true) failures. Updated from the build before with their data, and taken back to it: $(grep -c '^MONTH .*ok=yes$' "$out/month.log" 2>/dev/null || true)."
	grep -E '^(INSTALLED|WESTON|BAD|LOST|MONTH)' $r | sed 's/^/    /'
} >"$out/summary.md"
cat "$out/summary.md"
[ -n "${GITHUB_STEP_SUMMARY:-}" ] && cat "$out/summary.md" >>"$GITHUB_STEP_SUMMARY"
[ "$(grep -c '^APP .* id=none' $r || true)" = 0 ] || { echo "FAIL: an app has no desktop file to name it: $(grep '^APP .* id=none' $r | sed 's/.* package=\([^ ]*\).*/\1/' | paste -sd' ' -)"; exit 1; }
grep '^NOTE ' "$out/list.txt" || true
if [ -n "$hold" ] && [ -n "$bad" ]; then echo "::warning title=Apps held back::$bad failed the tests; the build before stays published"; fi
[ "$ok" = "$n" ] || [ -n "$hold" ] || { echo "FAIL: $((n - ok)) of $n apps did not draw, read their own German, show in the app menu, carry the certificates and a ready font list, have a catalog entry, run on the other machines, go to the build before and back or (the store) manage apps: $bad"; exit 1; }
# only a whole build: a run of a few chosen apps may not hold the two
if [ -z "${EDEL_APPS:-}" ]; then
	box $new "sh /alpine-apps/switch.sh /out/repo /out/repo.gpg" | grep -E '^(SWITCH|FAIL|PASS)' | tee -a $r
	grep -q "^PASS: every app moved" $r || { echo "FAIL: an app lost something between Flathub's build and ours"; exit 1; }
	# a machine with Flathub's default apps moves to ours, by this commit's own tool
	box $new "sh /alpine-apps/defaults.sh /out/repo /out/tool/debug/edel /out/system-packages" | tee "$out/defaults.txt" | grep -E '^(DEFAULTS|FAIL|PASS)' | tee -a $r
	grep -q "^PASS: the default apps moved" "$out/defaults.txt" || { tail -40 "$out/defaults.txt"; exit 1; }
fi
echo "PASS: $ok of $n apps built, signed, installed, shown in the app menu and drew in German"
