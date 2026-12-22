#!/bin/sh
# pack.sh REPO ID (M10.13, from build.sh when it builds to publish, in an alpine container, before
# sign.sh writes the summary): packs app ID's libraries into a few large files (an OSTree static
# delta from nothing), which Flatpak takes in place of thousands of small ones where a machine has no
# build of them yet. A web host answers "too many requests" to the thousands: GitHub Pages did on
# 2026-12-22, part way through one app. ID is the default app installed first, as the other apps' libraries are
# nearly all in it. Only that one is packed: each pack is a whole copy, and packing all would pass what
# the site may hold. Prints PACKED id=N files=N mib=N.
# pack.sh --self-test: packs a planted app's newest libraries and takes them with the small files gone.
set -eu

pack() {
	repo=$1 id=$2
	ref=$(ostree --repo=$repo refs | grep -x "runtime/$(echo $id | tr - _)\.Libs/x86_64/[^/]*" | sort -V | tail -1)
	[ -n "$ref" ] || { echo "FAIL: pack.sh: $id has no libraries in $repo"; exit 1; }
	# a build that did not change is packed again: the packs are not fetched with the history
	log=$(ostree --repo=$repo static-delta generate --empty --min-fallback-size=0 $ref 2>&1) || { echo "$log" | tail -5; echo "FAIL: pack.sh: $ref could not be packed"; exit 1; }
	ostree --repo=$repo static-delta list | grep -qx "$(ostree --repo=$repo rev-parse $ref)" || { echo "FAIL: pack.sh: no pack of $ref"; exit 1; }
	echo "PACKED id=$id files=$(find $repo/deltas -type f | wc -l) mib=$(du -sm $repo/deltas | cut -f1)"
}

if [ "$1" = --self-test ]; then
	t=$(mktemp -d); r=$t/repo; ostree --repo=$r init --mode=archive-z2; mkdir $t/f
	for b in 3.9 3.25; do echo "$b" >$t/f/file; ostree --repo=$r commit --branch=runtime/org.a.B_qt.Libs/x86_64/$b --tree=dir=$t/f >/dev/null; done
	pack $r org.a.B-qt >/dev/null
	if (pack $r org.a.Gone) >/dev/null; then echo "FAIL: --self-test: an app that is not there was packed"; exit 1; fi
	ostree --repo=$r summary -u; find $r/objects -name '*.filez' -delete
	ostree --repo=$t/new init --mode=bare-user; ostree --repo=$t/new remote add --no-gpg-verify r file://$r
	ostree --repo=$t/new pull --require-static-deltas r runtime/org.a.B_qt.Libs/x86_64/3.25 >/dev/null || { echo "FAIL: --self-test: the pack could not be taken"; exit 1; }
	[ "$(ostree --repo=$t/new cat r:runtime/org.a.B_qt.Libs/x86_64/3.25 /file)" = 3.25 ] || { echo "FAIL: --self-test: the pack holds the wrong file"; exit 1; }
	rm -rf $t; echo "PASS: pack.sh made 3 checks"; exit 0
fi
apk add -q ostree >/dev/null
pack "$1" "$2"
