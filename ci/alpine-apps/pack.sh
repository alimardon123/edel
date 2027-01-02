#!/bin/sh
# pack.sh REPO ID [DEFAULT...] (M10.13, from build.sh when it builds to publish, in an alpine container, before
# sign.sh writes the summary): packs app ID's libraries into a few large files (an OSTree static
# delta from nothing), which Flatpak takes in place of thousands of small ones where a machine has no
# build of them yet. A web host answers "too many requests" to the thousands: GitHub Pages did on
# 2026-12-22, part way through one app. ID is the default app installed first, as the other apps'
# libraries are nearly all in it. Only that one is packed whole: each such pack is a copy, and
# packing all would pass what the site may hold. Of each other app, what its libraries have beyond
# ID's is packed too (a delta from ID's), where that is under SMALL MiB, so an installation that
# holds this build of ID's libraries takes the app in one or two requests; the larger ones would
# fill the site. A DEFAULT, another default app, is packed so whatever it takes: every machine installs
# it, and Files came as 1,136 small files (M10.37). Each app itself, a few KiB beside its libraries, is one file from nothing: it came
# as about 40 requests, mostly one after another, which was most of an installation's time (1.7 to
# 1.0 s at 50 ms a request). ID's libraries are packed once more from the files Edel OS's own desktop
# holds (seed.sh, M10.37), which an Edel machine copies from itself. Prints PACKED id=N files=N mib=N small=N apps=N.
# pack.sh --self-test: packs a planted app's newest libraries and takes them with the small files gone.
set -eu
SMALL=5

# objects COMMIT: the content checksums of its files, sorted, each once
objects() { ostree --repo=$repo ls -RC $1 | awk '/^-/ { print $5 }' | sort -u; }

pack() {
	repo=$1 id=$2; shift 2; defaults=" $(echo "$*" | tr - _) "
	ref=$(ostree --repo=$repo refs | grep -x "runtime/$(echo $id | tr - _)\.Libs/x86_64/[^/]*" | sort -V | tail -1)
	[ -n "$ref" ] || { echo "FAIL: pack.sh: $id has no libraries in $repo"; exit 1; }
	# a build that did not change is packed again: the packs are not fetched with the history
	log=$(ostree --repo=$repo static-delta generate --empty --min-fallback-size=0 $ref 2>&1) || { echo "$log" | tail -5; echo "FAIL: pack.sh: $ref could not be packed"; exit 1; }
	ostree --repo=$repo static-delta list | grep -qx "$(ostree --repo=$repo rev-parse $ref)" || { echo "FAIL: pack.sh: no pack of $ref"; exit 1; }
	base=$(ostree --repo=$repo rev-parse $ref) small=0
	# and what they have beyond the files Edel OS's own desktop holds (seed.sh), for a machine that copied those
	if ostree --repo=$repo rev-parse seed/x86_64 >/dev/null 2>&1; then
		log=$(ostree --repo=$repo static-delta generate --from=$(ostree --repo=$repo rev-parse seed/x86_64) --to=$base --min-fallback-size=0 2>&1) || { echo "$log" | tail -5; echo "FAIL: pack.sh: $ref could not be packed from seed/x86_64"; exit 1; }
	fi
	objects $base >/tmp/pack.base
	for other in $(ostree --repo=$repo refs | grep -x "runtime/[^/]*\.Libs/x86_64/${ref##*/}" | grep -vxF "$ref"); do
		objects $other | comm -13 /tmp/pack.base - >/tmp/pack.new
		kib=$(sed "s|^\(..\)\(.*\)|$repo/objects/\1/\2.filez|" /tmp/pack.new | xargs -r ls -s 2>/dev/null | awk '{ n += $1 } END { print n + 0 }')
		name=${other#runtime/}; name=${name%%.Libs/*}
		case $defaults in *" $name "*) ;; *) [ $((kib / 1024)) -lt $SMALL ] || continue ;; esac
		log=$(ostree --repo=$repo static-delta generate --from=$base --min-fallback-size=0 $other 2>&1) || { echo "$log" | tail -5; echo "FAIL: pack.sh: $other could not be packed from $id"; exit 1; }
		small=$((small + 1))
	done
	apps=0
	for app in $(ostree --repo=$repo refs | grep '^app/'); do
		log=$(ostree --repo=$repo static-delta generate --empty --inline --min-fallback-size=0 $app 2>&1) || { echo "$log" | tail -5; echo "FAIL: pack.sh: $app could not be packed"; exit 1; }
		apps=$((apps + 1))
	done
	echo "PACKED id=$id files=$(find $repo/deltas -type f | wc -l) mib=$(du -sm $repo/deltas | cut -f1) small=$small apps=$apps"
}

if [ "$1" = --self-test ]; then
	t=$(mktemp -d); r=$t/repo; ostree --repo=$r init --mode=archive-z2; mkdir $t/f
	for b in 3.9 3.25; do echo "$b" >$t/f/file; ostree --repo=$r commit --branch=runtime/org.a.B_qt.Libs/x86_64/$b --tree=dir=$t/f >/dev/null; done
	# another app: B's newest file and one of its own; and one with more of its own than SMALL MiB
	echo own >$t/f/own; ostree --repo=$r commit --branch=runtime/org.c.C.Libs/x86_64/3.25 --tree=dir=$t/f >/dev/null
	head -c 6291456 /dev/urandom >$t/f/own; ostree --repo=$r commit --branch=runtime/org.d.D.Libs/x86_64/3.25 --tree=dir=$t/f >/dev/null
	echo app >$t/f/own; ostree --repo=$r commit --branch=app/org.c.C/x86_64/stable --tree=dir=$t/f >/dev/null
	# what a machine has itself: B's newest file, in a commit of its own making
	mkdir $t/own; cp $t/f/file $t/own/; echo 3.25 >$t/own/file
	for o in $r $t/mine; do [ -d $o ] || ostree --repo=$o init --mode=bare-user; ostree --repo=$o commit --branch=seed/x86_64 --timestamp=@0 --tree=dir=$t/own >/dev/null; done
	got=$(pack $r org.a.B-qt)
	case $got in *" small=1 apps=1") ;; *) echo "FAIL: --self-test: not one small pack and one app: $got"; exit 1 ;; esac
	case $(pack $r org.a.B-qt org.d.D) in *" small=2 apps=1") ;; *) echo "FAIL: --self-test: a large default app was not packed"; exit 1 ;; esac
	if (pack $r org.a.Gone) >/dev/null; then echo "FAIL: --self-test: an app that is not there was packed"; exit 1; fi
	ostree --repo=$r summary -u; find $r/objects -name '*.filez' -delete
	ostree --repo=$t/new init --mode=bare-user; ostree --repo=$t/new remote add --no-gpg-verify r file://$r
	ostree --repo=$t/new pull --require-static-deltas r runtime/org.a.B_qt.Libs/x86_64/3.25 >/dev/null || { echo "FAIL: --self-test: the pack could not be taken"; exit 1; }
	[ "$(ostree --repo=$t/new cat r:runtime/org.a.B_qt.Libs/x86_64/3.25 /file)" = 3.25 ] || { echo "FAIL: --self-test: the pack holds the wrong file"; exit 1; }
	ostree --repo=$t/new pull --require-static-deltas r runtime/org.c.C.Libs/x86_64/3.25 >/dev/null || { echo "FAIL: --self-test: another app's small pack could not be taken"; exit 1; }
	[ "$(ostree --repo=$t/new cat r:runtime/org.c.C.Libs/x86_64/3.25 /own)" = own ] || { echo "FAIL: --self-test: the small pack holds the wrong file"; exit 1; }
	ostree --repo=$t/new pull --require-static-deltas r app/org.c.C/x86_64/stable >/dev/null || { echo "FAIL: --self-test: a packed app could not be taken"; exit 1; }
	[ "$(ostree --repo=$t/new cat r:app/org.c.C/x86_64/stable /own)" = app ] || { echo "FAIL: --self-test: the packed app holds the wrong file"; exit 1; }
	ostree --repo=$r static-delta delete $(ostree --repo=$r rev-parse runtime/org.a.B_qt.Libs/x86_64/3.25) >/dev/null; ostree --repo=$r summary -u
	ostree --repo=$t/mine remote add --no-gpg-verify r file://$r
	ostree --repo=$t/mine pull --require-static-deltas r runtime/org.a.B_qt.Libs/x86_64/3.25 >/dev/null || { echo "FAIL: --self-test: the pack beyond a machine's own files could not be taken"; exit 1; }
	rm -rf $t; echo "PASS: pack.sh made 10 checks"; exit 0
fi
apk add -q ostree >/dev/null
pack "$@"
