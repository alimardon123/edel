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
apk add -q flatpak ostree glib gtk4.0 bubblewrap appstream-compose >/dev/null
# AppStream 1.2 draws the catalog's icons with vips, and does not start without its JPEG XL part
[ -z "$(apk search -qx vips-jxl)" ] || apk add -q vips-jxl >/dev/null
# lang PACKAGE...: each PACKAGE's translations package, where this branch has one
lang() { for p in "$@"; do apk search -qx $p-lang | grep -x $p-lang || true; done; }
# desktop ROOT PACKAGE...: the app's desktop file among PACKAGE's files: one shown in menus, with a
# command, the shortest name first (a settings entry beside the app is longer)
desktop() { r=$1; shift; for p in "$@"; do apk --root $r info -qL $p; done | grep '^usr/share/applications/.*\.desktop$' | awk '{print length, $0}' | sort -n | cut -d' ' -f2 | while read -r f; do grep -q '^Exec=' $r/$f && ! grep -qi '^NoDisplay=true' $r/$f && echo $f; done | head -1; }
# domains ROOT PACKAGE...: the German .mo files among PACKAGE's files, comma separated, or "-"
domains() { r=$1; shift; d=$(for p in "$@"; do apk --root $r info -qL $p; done | grep -E '^usr/share/locale/de(_DE)?/LC_MESSAGES/[^/]+\.mo$' | sed 's|.*/||' | sort -u | paste -sd, -); echo ${d:--}; }
# adds PACKAGE: the packages apps.list adds to PACKAGE's own (`+NAME`), ones its Alpine package needs
# but does not declare, where this branch has them; and for one of ours, its exact version, so a newer
# one of Alpine's, built without our change, never takes its place
adds() {
	for x in $(awk -v p=$1 '$1 == p { for (i = 3; i <= NF; i++) if ($i ~ /^\+/) print substr($i, 2) }' /alpine-apps/apps.list); do
		if apk search -qx $x | grep -qx $x; then echo $x; else echo "apps.sh: Alpine $v has no $x for $1" >&2; fi
	done
	[ -z "$ours" ] || for f in $ours/x86_64/$1-*.apk; do
		n=$(basename $f .apk | sed 's/\(.*\)-\([^-]*-r[0-9]*\)$/\1=\2/')
		case $n in *-dev=* | *'*'*) ;; *) echo $n ;; esac
	done
}
# png: the catalog's icons as PNG, the only ones Flatpak puts into a repository's catalog; before
# AppStream 1.2 they were always PNG
png=; appstreamcli compose --help 2>/dev/null | grep -q -e --image-format && png=--image-format=png
# launcher ROOT ID DESKTOP PACKAGE FILES: what the machine shows of an app, at FILES/share, under the
# app's ID, as Flatpak exports only files so named: its desktop file, its icons, its D-Bus service,
# its file types and its description, with the catalog entry stores and Settings read (AppStream's)
launcher() {
	r=$1/usr/share s=$5/share; icon=$(sed -n 's/^Icon=//p' $1/$3 | head -1)
	mkdir -p $s/applications $s/metainfo
	sed "s/^Icon=.*/Icon=$2/" $1/$3 >$s/applications/$2.desktop
	for i in $r/icons/hicolor/*/apps/$icon.* $r/icons/hicolor/*/apps/$icon-symbolic.*; do
		[ -f $i ] || continue
		n=${i##*/}; d=$s/icons/hicolor/${i#$r/icons/hicolor/}; mkdir -p ${d%/*}; cp $i ${d%/*}/$2${n#$icon}
	done
	for i in $r/dbus-1/services/$2.service $r/mime/packages/$2.xml; do
		[ -f $i ] || continue
		# Flatpak refuses a service named other than the app (Portfolio's, the machine's files app)
		case $i in *.service) grep -q "^Name=$2$" $i || continue ;; esac
		d=$s/${i#$r/}; mkdir -p ${d%/*}; cp $i $d
	done
	# an older desktop file's name becomes the app's ID, and a desktop file named twice (Characters)
	# counts once, or the catalog leaves the app out
	old=$(basename $3 .desktop)
	i=$(apk --root $1 info -qL $4 | grep -E '^usr/share/(metainfo|appdata)/.*\.xml$' | head -1)
	[ -z "$i" ] || sed "s|>$old\(\.desktop\)\?</id>|>$2</id>|; s|>$old\.desktop</launchable>|>$2.desktop</launchable>|" $1/$i | awk '!/<launchable/ || !seen[$0]++' >$s/metainfo/$2.metainfo.xml
	appstreamcli compose $png --prefix=/ --origin=$2 --components=$2 --result-root=$5 --data-dir=$s/app-info/xmls --icons-dir=$s/app-info/icons/flatpak $5 >$w/compose.log 2>&1 || { echo "NOTE id=$2 has no catalog entry: $(grep -E '^ *E:|rror' $w/compose.log | head -2 | tr '\n' ' ')"; }
}
# finish DIR ID RUNTIME COMMAND PACKAGE [LIBS]: DIR as an app: its metadata, with the permissions apps.list
# gives PACKAGE (`--...`, as in a Flathub manifest) besides the ones every app has, and the files the
# machine shows. LIBS is the commit of its own libraries, named in the metadata, as the program is in
# them: so a rebuild of the libraries is an update of the app, and undoing it takes both back (edel::app_undo)
finish() {
	printf '[Application]\nname=%s\nruntime=%s/x86_64/%s\nsdk=%s/x86_64/%s\ncommand=%s\n' $2 $3 $v $3 $v $4 >$1/metadata
	set -f
	flatpak build-finish --share=ipc --socket=wayland --device=dri $(awk -v p=$5 '$1 == p { for (i = 3; i <= NF; i++) if ($i ~ /^--/) print $i }' /alpine-apps/apps.list) ${6:+--metadata=X-Edel=libs=$6} $1 >$w/finish.log 2>&1 || { cat $w/finish.log; exit 1; }
	set +f
}
# ours: our own packages (packages/, built by ci/packages.sh for this branch), taken in place of Alpine's
ours=; if [ "$(cat /out/ours/branch 2>/dev/null)" = $v ]; then
	ours=/out/ours; cp $ours/keys/*.pub /etc/apk/keys/; echo $ours >>/etc/apk/repositories; apk update -q
fi
[ -d $repo/objects ] || ostree --repo=$repo init --mode=archive-z2
base_lang=$(lang gtk4.0 libadwaita glib)
case $layout in app) rt=org.edel.Platform; rpk="$RT $base_lang" ;; usr) rt=org.edel.Apps; rpk="$RT $base_lang $* $(for a in "$@"; do adds $a; done) $(lang "$@")" ;; self) ;; *) echo "apps.sh: no layout $layout (app, usr or self)"; exit 1 ;; esac
# runtime NAME ROOT: ROOT as the runtime NAME//BRANCH
runtime() {
	rm -rf $w/rt; mkdir -p $w/rt; runtime_tree $2 $w/rt/files
	# the record of the build: every Alpine package in it, with its version
	apk --root $2 info -v 2>/dev/null | sort >$w/rt/files/edel-packages.txt
	printf '[Runtime]\nname=%s\nruntime=%s/x86_64/%s\nsdk=%s/x86_64/%s\n' $1 $1 $v $1 $v >$w/rt/metadata
	# BEFORE: a build before this one, which differs in one file, so a run with no published
	# history can take an app to its next build and back (month.sh)
	was=; if [ -n "${BEFORE:-}" ]; then
		echo before >$w/rt/files/edel-before; commit $repo $w/rt runtime/$1/x86_64/$v
		was=$(ostree --repo=$repo rev-parse runtime/$1/x86_64/$v); rm $w/rt/files/edel-before
	fi
	commit $repo $w/rt runtime/$1/x86_64/$v
	echo "RUNTIME layout=$layout branch=$v name=$1 kib=$(du -sk $w/rt/files | cut -f1) packages=$(apk --root $2 info -q | wc -l)"
}
w=/tmp/w; rm -rf $w; mkdir -p $w
if [ $layout != self ]; then
	mk /tmp/rt $rpk; apk --root /tmp/rt info -q | sort >/tmp/rt.pk; runtime $rt /tmp/rt
fi
for app in "$@"; do
	if [ $layout = usr ]; then root=/tmp/rt; own=$app
	elif [ $layout = self ]; then root=/tmp/all; mk $root $RT $base_lang $app $(adds $app) $(lang $app); own=$(apk --root $root info -q); sh /alpine-apps/trim.sh $root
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
	launcher $root $id $f $app $a/files
	libs=; [ $layout != self ] || libs=$(ostree --repo=$repo rev-parse runtime/$rt/x86_64/$v)
	finish $a $id $rt $cmd $app $libs
	if [ -n "$was" ]; then
		sed -i "s/^libs=.*/libs=$was/" $a/metadata; commit $repo $a app/$id/x86_64/stable
		sed -i "s/^libs=.*/libs=$libs/" $a/metadata
	fi
	commit $repo $a app/$id/x86_64/stable
	echo "APP layout=$layout branch=$v package=$app id=$id upstream_id=$upstream command=$cmd domains=$(domains $root $app $(lang $app)) kib=$(du -sk $a/files | cut -f1) packages=$(echo $own | wc -w)"
done
flatpak build-update-repo $repo >/dev/null
echo "REPO layout=$layout branch=$v objects_kib=$(du -sk $repo/objects | cut -f1)"
