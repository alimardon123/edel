#!/bin/sh
# archive.sh REPO BEFORE LIST DIR KEYFILE (M10.12 and M10.16, from build.sh when it builds to
# publish, in an alpine container): the history archive, every version of Alpine's own apps for good.
# Each app whose build changed since BEFORE (lines "REF COMMIT", the repository as it was fetched)
# goes, with its runtime of own libraries, into one Flatpak repository of this run, signed with
# KEYFILE (sign.sh) and kept as DIR/apps-DAY-HHMM.tar (UTC; a day's second run never replaces the first's): a file two apps hold is in it once, where
# Flatpak's single-file bundles would each hold every library again. To install an old version,
# unpack it and add it as a remote; machines never update from it, as old builds keep old holes.
# LIST is apps.sh's output, which names each app's package. Prints one VERSION line an app, with the
# app's own version (Alpine's), and ARCHIVED apps=N kib=N.
# archive.sh --self-test: checks the choice of apps and the version read.
set -eu

# changed BEFORE AFTER: the app ids whose app or runtime (the id, dashes made _, .Libs) commit
# differs, from two lists of "REF COMMIT" lines
changed() {
	sed -n 's|^app/\([^/]*\)/x86_64/stable .*|\1|p' "$2" | while read -r id; do
		grep -E "^(app/$id/x86_64/stable|runtime/$(echo $id | tr - _).Libs/x86_64/[^ ]*) " "$2" | while read -r line; do
			grep -qxF "$line" "$1" || echo $id
		done
	done | sort -u
}
# version PACKAGE PACKAGES: PACKAGE's version from a list of NAME-VERSION-rN lines (apk info -v)
version() { sed -n "s/^$1-\([0-9][^-]*-r[0-9]*\)$/\1/p" "$2" | head -1; }

if [ "$1" = --self-test ]; then
	t=$(mktemp -d)
	printf 'app/org.a.A/x86_64/stable 1\nruntime/org.a.A.Libs/x86_64/3.25 2\napp/org.b.B/x86_64/stable 3\nruntime/org.b.B.Libs/x86_64/3.25 4\n' >$t/before
	printf 'app/org.a.A/x86_64/stable 1\nruntime/org.a.A.Libs/x86_64/3.25 2\napp/org.b.B/x86_64/stable 3\nruntime/org.b.B.Libs/x86_64/3.25 5\napp/org.c.C-qt/x86_64/stable 6\nruntime/org.c.C_qt.Libs/x86_64/3.25 7\nappstream/x86_64 8\n' >$t/after
	got=$(changed $t/before $t/after | paste -sd' ' -)
	[ "$got" = "org.b.B org.c.C-qt" ] || { echo "FAIL: --self-test: the changed apps were \"$got\""; exit 1; }
	[ -z "$(changed $t/after $t/after)" ] || { echo "FAIL: --self-test: an unchanged repository archived an app"; exit 1; }
	printf 'gnome-calculator-common-49.1-r0\ngnome-calculator-49.1-r0\nglib-2.86.0-r1\n' >$t/pk
	[ "$(version gnome-calculator $t/pk)" = 49.1-r0 ] || { echo "FAIL: --self-test: the version read was \"$(version gnome-calculator $t/pk)\""; exit 1; }
	rm -rf $t; echo "PASS: archive.sh made 3 checks"; exit 0
fi

repo=$1 before=$2 list=$3 dir=$4 key=$5
now=$(date -u +%Y-%m-%d-%H%M); day=${now%-*}; name=apps-$now; small=/tmp/$name
for r in $(ostree --repo=$repo refs); do echo "$r $(ostree --repo=$repo rev-parse $r)"; done >/tmp/after
ids=$(changed "$before" /tmp/after)
[ -n "$ids" ] || { echo "ARCHIVED apps=0 kib=0"; exit 0; }
rm -rf $small; mkdir -p $small "$dir"; ostree --repo=$small init --mode=archive-z2
for id in $ids; do
	refs=$(sed -n "s|^\(app/$id/x86_64/stable\) .*|\1|p; s|^\(runtime/$(echo $id | tr - _).Libs/x86_64/[^ ]*\) .*|\1|p" /tmp/after)
	ostree --repo=$small pull-local $repo $refs >/dev/null
	ostree --repo=$repo cat $(echo "$refs" | grep ^runtime/) /files/edel-packages.txt >/tmp/pk
	v=$(version "$(sed -n "s/^APP .* package=\([^ ]*\) id=$id .*/\1/p" "$list")" /tmp/pk)
	[ -n "$v" ] || { echo "FAIL: no version of $id among its packages"; exit 1; }
	echo "VERSION id=$id version=$v built=$day file=$name.tar"
done
sh "$(dirname "$0")/sign.sh" $small $key >/dev/null
tar -C /tmp -cf "$dir/$name.tar" $name
echo "ARCHIVED apps=$(echo $ids | wc -w) kib=$(du -k "$dir/$name.tar" | cut -f1)"
