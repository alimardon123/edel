# common.sh, sourced by the spike's scripts inside their containers (M10.9, M10.10).

# RT: the packages every Flatpak runtime the spike makes holds: musl, GTK 4, libadwaita, mesa, fonts,
# the certificates every secure connection is checked with,
# and, where the branch packages it, flatpak-spawn with prlimit, which glycin (GTK's image
# loaders) starts each loader with inside a sandbox
RT="musl busybox gtk4.0 libadwaita mesa-dri-gallium mesa-egl mesa-gl mesa-gles mesa-gbm font-dejavu fontconfig ca-certificates-bundle shared-mime-info hicolor-icon-theme adwaita-icon-theme"
apk search -qx flatpak-xdg-utils 2>/dev/null | grep -q . && RT="$RT flatpak-xdg-utils util-linux-misc"

# ms: milliseconds since the machine started, from /proc/uptime (10 ms steps)
ms() { awk '{printf "%d", $1 * 1000}' /proc/uptime; }

# start_weston: a headless Wayland compositor on wayland-1, drawing with the machine's own mesa
start_weston() {
	[ "$(id -u)" != 0 ] || apk add -q weston weston-backend-headless weston-shell-desktop mesa-dri-gallium font-dejavu >/dev/null
	export XDG_RUNTIME_DIR=/tmp/xdg-$(id -u) WAYLAND_DISPLAY=wayland-1
	mkdir -p -m 700 $XDG_RUNTIME_DIR
	rm -f $XDG_RUNTIME_DIR/wayland-1 # what a compositor that stopped left would pass for this one
	weston --backend=headless --socket=wayland-1 --width=1280 --height=800 >/tmp/weston.log 2>&1 &
	i=0; while [ $i -lt 100 ] && [ ! -S $XDG_RUNTIME_DIR/wayland-1 ]; do sleep 0.1; i=$((i + 1)); done
}

# first_frame FIELDS BINARY COMMAND...: starts COMMAND (an app that logs its Wayland requests,
# WAYLAND_DEBUG=1), waits up to 60 s for its first buffer on a surface, waits 3 s more, then prints
# a RESULT line: FIELDS, whether it drew, the milliseconds to the first frame and the memory of the
# process running BINARY (its proportional set size), and stops it.
first_frame() {
	fields=$1 bin=$2; shift 2
	rm -f /tmp/wl.log; t0=$(ms)
	"$@" 2>/tmp/wl.log >/dev/null &
	i=0; while [ $i -lt 6000 ] && ! grep -q 'attach(wl_buffer' /tmp/wl.log 2>/dev/null; do sleep 0.01; i=$((i + 1)); done
	t1=$(ms); sleep 3
	pid=; for q in $(pgrep -f "$bin"); do case $(readlink /proc/$q/exe) in *"$bin") pid=$q ;; esac; done
	pss=$(awk '/^Pss:/{print $2}' /proc/${pid:-0}/smaps_rollup 2>/dev/null)
	drew=no; grep -q 'attach(wl_buffer' /tmp/wl.log && drew=yes
	echo "RESULT $fields drew=$drew first_frame_ms=$((t1 - t0)) pss_kib=${pss:-0}"
	[ $drew = yes ] || grep -v '^\[' /tmp/wl.log | head -8
	pkill -f "$bin"; sleep 1
}

# mk DIR PACKAGE...: a fresh root at DIR with this branch's PACKAGEs installed, by apk
mk() { r=$1; shift; rm -rf $r; mkdir -p $r/etc/apk; cp -r /etc/apk/keys /etc/apk/repositories $r/etc/apk/; apk add -q --root $r --initdb "$@" >/dev/null; }

# desktop_packages FILE: those of the packages FILE names that this branch has, the kernel and its firmware
# left out; apk also names every package that provides one of them
desktop_packages() {
	tr ' ' '\n' <"$1" | grep -v '^linux-' | sort -u >/tmp/listed
	apk search -qx $(cat /tmp/listed) | grep -xF -f /tmp/listed | sort -u
}

# commit REPO DIR REF: DIR (metadata and files/) as REF in the Flatpak repository REPO, with the
# metadata Flatpak checks, byte for byte; Flatpak refuses setuid and setgid files (util-linux's wall); every file is
# readable by everyone, so a person's own installation can take the machine's (Alpine's dbus-daemon-launch-helper is not); a tree that did not change makes no new commit, so people get no update for it
commit() {
	chmod -R ug-s,a+rX $2
	md=$(cat $2/metadata; printf x); md=${md%x}
	ostree --repo=$1 commit --skip-if-unchanged --branch=$3 --tree=dir=$2 --owner-uid=0 --owner-gid=0 --add-metadata-string=xa.metadata="$md" >/dev/null
}

# changed BEFORE AFTER: the app ids whose app or runtime (the id, dashes made _, .Libs) commit
# differs, from two lists of "REF COMMIT" lines
changed() {
	sed -n 's|^app/\([^/]*\)/x86_64/stable .*|\1|p' "$2" | while read -r id; do
		grep -E "^(app/$id/x86_64/stable|runtime/$(echo $id | tr - _).Libs/x86_64/[^ ]*) " "$2" | while read -r line; do
			grep -qxF "$line" "$1" || echo $id
		done
	done | sort -u
}

# sandbox_frame FIELDS DOMAINS COMMAND...: as first_frame, for an app run by `flatpak run`, whatever
# program it really is (a gjs app's process is gjs): waits for its first buffer, then sums the memory
# of every process in a sandbox (a mount namespace other than ours) and says whether one of them has mapped a
# German translation of DOMAINS (comma separated .mo names; "-" when the app carries no German), as
# musl's and GNU's gettext map the .mo files they read. Prints a RESULT line, with the Wayland
# interfaces the app bound and those it was offered, and stops the sandbox. Only processes that
# were not there before the app started count: on a host, other services have namespaces of their
# own, and the first runs of oldest.sh on a GitHub runner killed the runner this way.
foreign() {
	for q in $(ls /proc | grep -E '^[0-9]+$'); do
		[ "$(readlink /proc/$q/ns/mnt 2>/dev/null)" = "$(readlink /proc/self/ns/mnt)" ] && continue
		case " $before " in *" $q "*) ;; *) echo $q ;; esac
	done
}
sandbox_frame() {
	fields=$1 domains=$2; shift 2
	before=; before=$(foreign | paste -sd' ' -)
	rm -f /tmp/wl.log; t0=$(ms)
	"$@" 2>/tmp/wl.log >/dev/null </dev/null &
	i=0; while [ $i -lt 6000 ] && ! grep -q 'attach(wl_buffer' /tmp/wl.log 2>/dev/null; do sleep 0.01; i=$((i + 1)); done
	t1=$(ms); sleep 3
	pss=0 mo=no
	for q in $(foreign); do
		[ -r /proc/$q/smaps_rollup ] || continue
		p=$(awk '/^Pss:/{print $2}' /proc/$q/smaps_rollup 2>/dev/null); pss=$((pss + ${p:-0}))
		for d in $(echo "$domains" | tr , ' '); do grep -q "/de[^/]*/LC_MESSAGES/$d\$" /proc/$q/maps 2>/dev/null && mo=yes; done
	done
	[ "$domains" = - ] && mo=none
	drew=no; grep -q 'attach(wl_buffer' /tmp/wl.log && drew=yes
	# the Wayland interfaces the app bound, and those the compositor offered it, from its log
	binds=$(sed -n 's/.*wl_registry[#@][0-9]*\.bind([0-9]*, "\([^"]*\)".*/\1/p' /tmp/wl.log | sort -u | paste -sd, -)
	offered=$(sed -n 's/.*wl_registry[#@][0-9]*\.global([0-9]*, "\([^"]*\)".*/\1/p' /tmp/wl.log | sort -u | paste -sd, -)
	echo "RESULT $fields drew=$drew translated=$mo first_frame_ms=$((t1 - t0)) pss_kib=$pss binds=${binds:--} offered=${offered:--}"
	[ $drew = yes ] || grep -v '^\[' /tmp/wl.log | tail -6
	# stop everything in a sandbox, so an app that hangs leaves nothing to the next
	for q in $(foreign); do kill -9 $q 2>/dev/null; done
	pkill -f 'flatpak run' 2>/dev/null; sleep 1
}

# the runtime's font settings beside Alpine's: where its ready cache is, and the fonts of the machine
# and the person, where Flatpak shows them (as Flathub's runtimes have in their 50-flatpak.conf)
fonts_conf() { cat <<'EOF'
<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "fonts.dtd">
<fontconfig>
	<!-- the list of the runtime's own fonts, made when it was built, so no first start makes it -->
	<cachedir>/usr/cache/fontconfig</cachedir>
	<!-- the machine's fonts and the person's own, where Flatpak shows them, with their lists -->
	<dir>/run/host/fonts</dir>
	<dir>/run/host/local-fonts</dir>
	<dir>/run/host/user-fonts</dir>
	<cachedir prefix="xdg">fontconfig</cachedir>
	<cachedir>/run/host/fonts-cache</cachedir>
	<cachedir>/run/host/user-fonts-cache</cachedir>
	<include ignore_missing="yes">/run/host/font-dirs.xml</include>
</fontconfig>
EOF
}

# runtime_tree ROOT FILES [nogl]: a Flatpak runtime's files/ at FILES from ROOT (made by mk, its package
# list in ROOT.pk), with the font, icon and schema caches made ahead; nogl takes the graphics driver out.
runtime_tree() {
	mkdir -p $2
	# the runtime: Flatpak mounts files/ at /usr and links /lib to /usr/lib, so /lib's files move into usr/lib
	cp -a $1/usr/. $2/; cp -a $1/lib/. $2/lib/; cp -a $1/bin/. $2/bin/ 2>/dev/null || true
	if [ "${3:-}" = nogl ]; then
		for p in $(grep -E '^(mesa(-egl|-gl|-gles|-gbm|-dri-gallium)?|libdrm|llvm[0-9]*-libs)$' $1.pk); do
			apk --root $1 info -qL $p | while read -r f; do case $f in usr/*) rm -f $2/${f#usr/} ;; lib/*) rm -f $2/lib/${f#lib/} ;; esac; done
		done
	fi
	# GTK 3's words for the makers of interfaces, 18 MB no app shows a person
	rm -f $2/share/locale/*/LC_MESSAGES/gtk30-properties.mo
	mkdir -p $2/etc $2/cache
	# the settings its packages ship: Flatpak shows them at /etc
	for e in fonts ssl xdg gtk-3.0; do [ ! -d $1/etc/$e ] || cp -a $1/etc/$e $2/etc/; done
	fonts_conf >$2/etc/fonts/conf.d/50-flatpak.conf
	# the font cache holds its folders' times, so they are fixed and it is made again: the same
	# packages then give the same runtime, byte for byte, and no update
	find $1/usr/share/fonts $2/share/fonts -type d -exec touch -d @0 {} + 2>/dev/null || true
	rm -rf $1/var/cache/fontconfig; SOURCE_DATE_EPOCH=0 fc-cache -s -f -y $1 >/dev/null 2>&1 || true
	cp -a $1/var/cache/fontconfig $2/cache/ 2>/dev/null || true
	for t in $2/share/icons/*/; do [ -f $t/index.theme ] && gtk4-update-icon-cache -q -f $t; done
	glib-compile-schemas $2/share/glib-2.0/schemas
	printf '/app/lib\n/usr/lib\n' >$2/etc/ld-musl-x86_64.path
}
