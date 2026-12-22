#!/bin/sh
# hold.sh REPO BEFORE ID... (M10.15, from build.sh when it builds to publish, in an alpine container
# with ostree): each app ID, whose new build failed its tests, goes back in the Flatpak repository
# REPO to the build people have, its libraries with it, so the other apps publish without it. BEFORE
# holds the published builds (lines "REF COMMIT"); an app or a branch of libraries that was never
# published leaves the repository. Run before sign.sh prunes, or the held build loses the one before
# it, which undo takes (M7.20). Prints a HELD line each, with "back" or "left out".
# hold.sh --self-test: holds a planted app back while another keeps its new build.
set -eu

hold() {
	repo=$1 before=$2; shift 2
	for id in "$@"; do
		how="left out"
		for ref in $(ostree --repo=$repo refs | grep -xE "app/$id/x86_64/stable|runtime/$(echo $id | tr - _)\.Libs/x86_64/[^/]*"); do
			was=$(awk -v r="$ref" '$1 == r { print $2 }' "$before")
			if [ -n "$was" ]; then ostree --repo=$repo reset $ref $was; how=back
			else ostree --repo=$repo refs --delete $ref; fi
		done
		echo "HELD id=$id how=$how"
	done
}

if [ "$1" = --self-test ]; then
	t=$(mktemp -d); r=$t/repo; ostree --repo=$r init --mode=archive-z2
	put() { mkdir -p $t/f; echo "$2" >$t/f/file; ostree --repo=$r commit --branch=$1 --tree=dir=$t/f >/dev/null; }
	refs() { for x in $(ostree --repo=$r refs | sort); do echo "$x $(ostree --repo=$r rev-parse $x)"; done; }
	for n in 1 2; do for a in org.a.Good org.b.Bad-qt; do put app/$a/x86_64/stable $a$n; put runtime/$(echo $a | tr - _).Libs/x86_64/3.25 $a$n; done; done
	refs >$t/before
	for a in org.a.Good org.b.Bad-qt org.c.New; do put app/$a/x86_64/stable $a-3; put runtime/$(echo $a | tr - _).Libs/x86_64/3.26 $a-3; done
	refs >$t/new
	hold $r $t/before org.b.Bad-qt org.c.New >$t/said
	refs >$t/after
	fail() { echo "FAIL: --self-test: $1"; cat $t/said $t/after; exit 1; }
	[ "$(grep Bad $t/after)" = "$(grep Bad $t/before)" ] || fail "the broken app was not put back"
	[ "$(grep Good $t/after)" = "$(grep Good $t/new)" ] || fail "the working app lost its new build"
	! grep -q New $t/after || fail "a new app that never worked stayed"
	[ "$(paste -sd';' $t/said)" = "HELD id=org.b.Bad-qt how=back;HELD id=org.c.New how=left out" ] || fail "the lines printed are wrong"
	ostree --repo=$r rev-parse app/org.b.Bad-qt/x86_64/stable^ >/dev/null || fail "the held build lost the one before it"
	rm -rf "$t"; echo "PASS: hold.sh made 5 checks"; exit 0
fi
hold "$@"
