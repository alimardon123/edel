#!/bin/sh
# apps.sh LAYOUT REPO APP... (the native Alpine apps tests, 2026-12-18), in an alpine container: this
# branch's Alpine packages APP... as Flatpak apps in REPO, a Flatpak repository (made if missing, kept
# if there, so several branches can follow each other in one). Each app's ID and command come from its
# own desktop file, so its data folder is the one every other build of it uses. Two layouts:
#   app  the runtime org.edel.Platform//BRANCH carries the toolkit and its translations; each app is
#        the packages it adds on top, with their translations, /usr becoming /app (as runtime.sh)
#   usr  the runtime org.edel.Apps//BRANCH carries the toolkit and every app, unmoved at /usr, as Alpine
#        built them; each app is a stub holding only its metadata
#   self each app carries everything it needs, unmoved at /usr, in a runtime of its own, ID.Libs//BRANCH,
#        with a stub app: no runtime is shared, but Flatpak keeps a file two apps hold once, on disk
#        and in a download, as it stores files by their content
# Apps stay on the branch `stable`; only the runtime they name moves with Alpine's branch. Prints one
# APP line each, with the German translation files (DOMAINS) its packages carry, for run-apps.sh.
set -eu
. /alpine-apps/common.sh
layout=$1 repo=$2; shift 2
v=$(cut -d. -f1,2 /etc/alpine-release)
apk add -q flatpak ostree glib gtk4.0 >/dev/null
# lang PACKAGE...: each PACKAGE's translations package, where this branch has one
lang() { for p in "$@"; do apk search -qx $p-lang | grep -x $p-lang || true; done; }
# desktop ROOT PACKAGE...: the app's desktop file among PACKAGE's files: one shown in menus, with a
# command, the shortest name first (a settings entry beside the app is longer)
desktop() { r=$1; shift; for p in "$@"; do apk --root $r info -qL $p; done | grep '^usr/share/applications/.*\.desktop$' | awk '{print length, $0}' | sort -n | cut -d' ' -f2 | while read -r f; do grep -q '^Exec=' $r/$f && ! grep -qi '^NoDisplay=true' $r/$f && echo $f; done | head -1; }
# domains ROOT PACKAGE...: the German .mo files among PACKAGE's files, comma separated, or "-"
domains() { r=$1; shift; d=$(for p in "$@"; do apk --root $r info -qL $p; done | grep -E '^usr/share/locale/de(_DE)?/LC_MESSAGES/[^/]+\.mo$' | sed 's|.*/||' | sort -u | paste -sd, -); echo ${d:--}; }
# adds PACKAGE: the packages apps.list adds to PACKAGE's own (`+NAME`), ones its Alpine package needs
# but does not declare
adds() { awk -v p=$1 '$1 == p { for (i = 3; i <= NF; i++) if ($i ~ /^\+/) print substr($i, 2) }' /alpine-apps/apps.list; }
# meta ID RUNTIME COMMAND PACKAGE: an app's metadata, with the lines apps.list gives PACKAGE's sandbox
# (devices= there replaces the common dri)
meta() {
	extra=$(awk -v p=$4 '$1 == p { for (i = 3; i <= NF; i++) if ($i !~ /^\+/) print $i }' /alpine-apps/apps.list)
	printf '[Application]\nname=%s\nruntime=%s/x86_64/%s\nsdk=%s/x86_64/%s\ncommand=%s\n\n[Context]\nshared=ipc;network;\nsockets=wayland;pulseaudio;\n' $1 $2 $v $2 $v $3
	echo "$extra" | grep -q '^devices=' || echo 'devices=dri;'
	[ -z "$extra" ] || echo "$extra"
}
[ -d $repo/objects ] || ostree --repo=$repo init --mode=archive-z2
base_lang=$(lang gtk4.0 libadwaita glib)
case $layout in app) rt=org.edel.Platform; rpk="$RT $base_lang" ;; usr) rt=org.edel.Apps; rpk="$RT $base_lang $* $(for a in "$@"; do adds $a; done) $(lang "$@")" ;; self) ;; *) echo "apps.sh: no layout $layout (app, usr or self)"; exit 1 ;; esac
# runtime NAME ROOT: ROOT as the runtime NAME//BRANCH
runtime() {
	rm -rf $w/rt; mkdir -p $w/rt; runtime_tree $2 $w/rt/files
	# the record of the build: every Alpine package in it, with its version
	apk --root $2 info -v 2>/dev/null | sort >$w/rt/files/edel-packages.txt
	printf '[Runtime]\nname=%s\nruntime=%s/x86_64/%s\nsdk=%s/x86_64/%s\n' $1 $1 $v $1 $v >$w/rt/metadata
	commit $repo $w/rt runtime/$1/x86_64/$v
	echo "RUNTIME layout=$layout branch=$v name=$1 kib=$(du -sk $w/rt/files | cut -f1) packages=$(apk --root $2 info -q | wc -l)"
}
w=/tmp/w; rm -rf $w; mkdir -p $w
if [ $layout != self ]; then
	mk /tmp/rt $rpk; apk --root /tmp/rt info -q | sort >/tmp/rt.pk; runtime $rt /tmp/rt
fi
for app in "$@"; do
	if [ $layout = usr ]; then root=/tmp/rt; own=$app
	elif [ $layout = self ]; then root=/tmp/all; mk $root $RT $base_lang $app $(adds $app) $(lang $app); own=$(apk --root $root info -q)
	else
		root=/tmp/all; mk $root $RT $app $(adds $app) $(lang $app); apk --root $root info -q | sort >/tmp/all.pk
		own=$(comm -13 /tmp/rt.pk /tmp/all.pk)
	fi
	f=$(desktop $root $app)
	[ -n "$f" ] || { echo "APP layout=$layout branch=$v package=$app id=none"; continue; }
	id=$(basename $f .desktop); cmd=$(sed -n 's/^Exec=\([^ ]*\).*/\1/p' $root/$f | head -1); cmd=${cmd##*/}
	# an app D-Bus starts (Exec=gapplication launch ID) is started by its own program instead
	[ "$cmd" = gapplication ] && cmd=$(apk --root $root info -qL $app | sed -n 's|^usr/bin/||p' | head -1)
	# Flatpak takes an ID of three parts or more, as upstream's are; an older desktop file's name is not
	upstream=yes; case $id in *.*.*) ;; *) id=org.edel.$(echo $id | tr -c 'A-Za-z0-9_\n' _); upstream=no ;; esac
	# a runtime's name may hold a dash in its last part only
	[ $layout = self ] && { rt=$(echo $id | tr - _).Libs; runtime $rt $root; }
	a=$w/$id; rm -rf $a; mkdir -p $a/files
	if [ $layout = app ]; then
		for p in $own; do apk --root $root info -qL $p; done | while read -r g; do
			case $g in usr/*) d=$a/files/${g#usr/} ;; lib/*) d=$a/files/lib/${g#lib/} ;; *) continue ;; esac
			mkdir -p $(dirname $d); cp -a $root/$g $d
		done
		[ -d $a/files/share/glib-2.0/schemas ] && glib-compile-schemas $a/files/share/glib-2.0/schemas
	fi
	meta $id $rt $cmd $app >$a/metadata
	commit $repo $a app/$id/x86_64/stable
	echo "APP layout=$layout branch=$v package=$app id=$id upstream_id=$upstream command=$cmd domains=$(domains $root $app $(lang $app)) kib=$(du -sk $a/files | cut -f1) packages=$(echo $own | wc -w)"
done
flatpak build-update-repo $repo >/dev/null
echo "REPO layout=$layout branch=$v objects_kib=$(du -sk $repo/objects | cut -f1)"
