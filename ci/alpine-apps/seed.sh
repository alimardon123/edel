#!/bin/sh
# seed.sh REPO ID PACKAGES (M10.37, from build.sh when it builds to publish, in an alpine container,
# before pack.sh): says which files of app ID's libraries Edel OS's own desktop holds too, so a machine
# copies those from itself and downloads the rest (crates/edel/src/own_files.rs). PACKAGES is the
# desktop's list, from the image's own build plan; those this branch does not have, our own, are left
# out. The answer is one commit in REPO, the ref `seed/x86_64`, with one flat folder: each file of SMALL
# KiB or more that is the same byte for byte at the same place below /usr, named by its checksum in
# OSTree, and the file `list`, a line "CHECKSUM PLACE" for each, which a machine reads first. Its files
# are the libraries' own objects, so it takes no room; pack.sh then packs what the libraries have
# beyond it. Prints SEED files=N mib=N of=N.
# seed.sh --self-test: makes one from planted libraries and a planted system.
set -eu
. "$(dirname "$0")/common.sh"
SMALL=16

# seed REPO ID ROOT: the commit, from the system at ROOT
seed() {
	repo=$1 root=$3
	ref=$(ostree --repo=$repo refs | grep -x "runtime/$(echo $2 | tr - _)\.Libs/x86_64/[^/]*" | sort -V | tail -1)
	[ -n "$ref" ] || { echo "FAIL: seed.sh: $2 has no libraries in $repo"; exit 1; }
	w=$(mktemp -d); mkdir $w/flat
	# with no cache, or the store keeps every file a second time, unpacked, and the site holds it too
	ostree --repo=$repo checkout --user-mode --disable-cache $ref $w/libs
	# mode, owner, group, size, checksum and place
	ostree --repo=$repo ls -R -C $ref /files | sed -n 's/^-[0-9]* *[0-9]* *[0-9]* *\([0-9]*\) \([0-9a-f]\{64\}\) \/files\//\1 \2 /p' | sort -k3 | while read -r size sum f; do
		[ $size -ge $((SMALL * 1024)) ] || continue
		# usr/lib and lib are one folder in an app (common.sh's runtime_tree)
		[ -f "$root/usr/$f" ] && [ ! -L "$root/usr/$f" ] && cmp -s "$w/libs/files/$f" "$root/usr/$f" || continue
		cp -p "$w/libs/files/$f" $w/flat/$sum; echo "$sum $f"
	done >$w/list
	n=$(wc -l <$w/list); [ $n -gt 0 ] || { echo "FAIL: seed.sh: the desktop holds none of $2's files"; exit 1; }
	chmod 644 $w/list; mv $w/list $w/flat/list
	ostree --repo=$repo commit --skip-if-unchanged --branch=seed/x86_64 --tree=dir=$w/flat --owner-uid=0 --owner-gid=0 >/dev/null
	echo "SEED files=$n mib=$(du -sm $w/flat | cut -f1) of=$(du -sm $w/libs | cut -f1)"
	rm -rf $w
}

if [ "$1" = --self-test ]; then
	t=$(mktemp -d); mkdir -p $t/libs/files/lib/x $t/sys/usr/lib/x
	big() { head -c 20000 /dev/urandom >$1; }
	big "$t/libs/files/lib/x/the same"; cp "$t/libs/files/lib/x/the same" $t/sys/usr/lib/x/
	big $t/libs/files/lib/other; big $t/sys/usr/lib/other
	big $t/libs/files/lib/only; echo small | tee $t/libs/files/lib/small >$t/sys/usr/lib/small
	ostree --repo=$t/repo init --mode=archive-z2
	ostree --repo=$t/repo commit --branch=runtime/org.a.B_qt.Libs/x86_64/3.25 --tree=dir=$t/libs --owner-uid=0 --owner-gid=0 >/dev/null
	before=$(find $t/repo/objects -name '*.filez' | wc -l)
	seed $t/repo org.a.B-qt $t/sys >/dev/null
	[ "$(ostree --repo=$t/repo cat seed/x86_64 /list | cut -d' ' -f2-)" = "lib/x/the same" ] || { echo "FAIL: seed.sh --self-test: not the one file both have"; exit 1; }
	[ "$(find $t/repo/objects -name '*.filez' | wc -l)" = $((before + 1)) ] || { echo "FAIL: seed.sh --self-test: the seed stored files again"; exit 1; }
	[ -z "$(find $t/repo/uncompressed-objects-cache -type f 2>/dev/null)" ] || { echo "FAIL: seed.sh --self-test: the store holds its files unpacked too"; exit 1; }
	rm -rf $t; echo "PASS: seed.sh made 3 checks"; exit 0
fi
apk add -q ostree >/dev/null
root=/tmp/system; mkdir -p $root/etc/apk; cp -r /etc/apk/keys /etc/apk/repositories $root/etc/apk/
apk add -q --root $root --initdb --no-scripts $(desktop_packages "$3") >/dev/null
seed "$1" "$2" $root
