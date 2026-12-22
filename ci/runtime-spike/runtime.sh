#!/bin/sh
# runtime.sh [nogl] (M10.10), in an alpine container: a Flatpak runtime, org.edel.Platform//BRANCH, made
# from that branch's packages (musl, GTK 4, libadwaita, mesa and fonts, with their caches made ahead),
# and on it each app of $APPS (default: GNOME Calculator), made from the packages it adds on top, /usr
# becoming /app; all committed to /out/repo-BRANCH, a Flatpak repository. With nogl the runtime carries
# no graphics driver (mesa's files are taken out), for a machine to lend its own; the repository is then
# /out/repo-BRANCH-nogl.
set -eu
. /alpine-apps/common.sh
v=$(cut -d. -f1,2 /etc/alpine-release)
repo=/out/repo-$v; [ "${1:-}" = nogl ] && repo=$repo-nogl
apk add -q flatpak ostree glib gtk4.0 >/dev/null
mk /tmp/rt $RT
apk --root /tmp/rt info -q | sort >/tmp/rt.pk
w=/tmp/w; rm -rf $w $repo; mkdir -p $w/rt/files
ostree --repo=$repo init --mode=archive-z2
runtime_tree /tmp/rt $w/rt/files ${1:-}
printf '[Runtime]\nname=org.edel.Platform\nruntime=org.edel.Platform/x86_64/%s\nsdk=org.edel.Platform/x86_64/%s\n' $v $v >$w/rt/metadata
commit $repo $w/rt runtime/org.edel.Platform/x86_64/$v
echo "RUNTIME branch=$v gl=${1:-yes} kib=$(du -sk $w/rt/files | cut -f1) packages=$(wc -l </tmp/rt.pk)"
for app in ${APPS:-gnome-calculator}; do
	case $app in gnome-calculator) id=org.gnome.Calculator ;; gnome-text-editor) id=org.gnome.TextEditor ;; gnome-clocks) id=org.gnome.clocks ;; *) id=org.edel.$app ;; esac
	mk /tmp/all $RT $app; apk --root /tmp/all info -q | sort >/tmp/all.pk
	a=$w/$id; mkdir -p $a/files
	# the app: the files of every package it adds on top, /usr becoming /app
	for p in $(comm -13 /tmp/rt.pk /tmp/all.pk); do apk --root /tmp/all info -qL $p; done | while read -r f; do
		case $f in usr/*) d=$a/files/${f#usr/} ;; lib/*) d=$a/files/lib/${f#lib/} ;; *) continue ;; esac
		mkdir -p $(dirname $d); cp -a /tmp/all/$f $d
	done
	[ -d $a/files/share/glib-2.0/schemas ] && glib-compile-schemas $a/files/share/glib-2.0/schemas
	printf '[Application]\nname=%s\nruntime=org.edel.Platform/x86_64/%s\nsdk=org.edel.Platform/x86_64/%s\ncommand=%s\n\n[Context]\nshared=ipc;\nsockets=wayland;\ndevices=dri;\n' $id $v $v $app >$a/metadata
	commit $repo $a app/$id/x86_64/stable
	echo "APP branch=$v id=$id kib=$(du -sk $a/files | cut -f1) packages=$(comm -13 /tmp/rt.pk /tmp/all.pk | wc -l)"
done
flatpak build-update-repo $repo >/dev/null
echo "REPO branch=$v gl=${1:-yes} objects_kib=$(du -sk $repo/objects | cut -f1)"
