#!/bin/sh
# month.sh REPO EDEL LIST (M10.15), in a privileged alpine container: what a person meets when the
# month's builds arrive. Every app of LIST (apps.sh's APP lines) with a build before this one in the
# signed Flatpak repository REPO (its key in REPO.gpg) is a default app of a machine that runs that
# build before, and a person has used it. The musl build of the tool, EDEL, then updates the apps
# with `edel update`: each app must draw with the person's data still there. Then it undoes each
# app's update alone: the app and its own libraries must both be on the build before, no other app
# changed, the person's data back from the copy, and the app must draw, on the data the newer build
# wrote too. A build from before the apps named their libraries' (2026-12-22) is not gone back to.
# Prints a MONTH line an app, ending ok=yes or ok=no.
set -u
here=$(dirname "$0"); . "$here/common.sh"
repo=$1 edel=$2 list=$3
. /src/ci/names.sh
person() { su person -s /bin/sh -c "export HOME=/home/person XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR WAYLAND_DISPLAY=wayland-1; $1"; }
weston() { su person -s /bin/sh -c ". $here/common.sh; start_weston"; }
# draws ID: yes when the app's window draws for the person. A compositor that stopped is started
# again and says why it stopped, as in run-apps.sh, or every app after it fails
draws() {
	pgrep -x weston >/dev/null || { echo "WESTON restarted: $(tail -2 /tmp/weston.log | tr '\n' ' ')" >&2; weston; }
	sandbox_frame "id=$1" - su person -s /bin/sh -c "export HOME=/home/person XDG_RUNTIME_DIR=/tmp/xdg-1000 WAYLAND_DISPLAY=wayland-1 WAYLAND_DEBUG=1; exec dbus-run-session -- flatpak run $1" | sed -n 's/^RESULT .* drew=\([^ ]*\).*/\1/p'
}
apk add -q flatpak ostree dbus busybox-extras weston weston-backend-headless weston-shell-desktop mesa-dri-gallium font-dejavu e2fsprogs >/dev/null
# a data partition of its own, as a machine has: `edel` copies no data on a disk nearly full
truncate -s 24G /var/data.img; mkfs.ext4 -q /var/data.img; mkdir -p /data; mount -o loop /var/data.img /data || { echo "FAIL: no data partition"; exit 1; }
adduser -D -u 1000 person; mkdir -p /run/dbus; dbus-daemon --system --fork
export XDG_RUNTIME_DIR=/tmp/xdg-1000
weston
busybox-extras httpd -p 127.0.0.1:8097 -h "$repo"
mkdir -p /etc/flatpak/installations.d "$(dirname "$own_apps_repo_file")" "$(dirname "$default_apps_list")"
printf '[Installation "edel"]\nPath=%s\nStorageType=harddisk\n' "$default_apps" >/etc/flatpak/installations.d/edel.conf
sed "s|^Url=.*|Url=http://127.0.0.1:8097/|; s|^GPGKey=.*|GPGKey=$(base64 -w0 <"$repo.gpg")|" "/src/features/apps$own_apps_repo_file" >"$own_apps_repo_file"
cp "$own_apps_repo_file" "$flathub_repo_file"   # the installation's own remote: no app here comes from it
f="flatpak --installation=edel"
now() { $f info --show-commit $1 2>/dev/null | cut -c1-64; }
all() { $f list --columns=ref,active | grep -vE "^($1|$(echo $1 | tr - _)\.Libs)/" | sort; }
ids=; for id in $(sed -n 's/^APP .* id=\([^ ]*\) .*/\1/p' "$list"); do
	ostree --repo=$repo rev-parse app/$id/x86_64/stable^ >/dev/null 2>&1 && ids="$ids $id" || echo "MONTH id=$id skipped=new ok=yes"
done
[ -n "$ids" ] || exit 0
printf 'format = 1\nflatpak = []\nflatpak_own = [%s]\n' "$(for id in $ids; do printf '"%s", ' $id; done | sed 's/, $//')" >"$default_apps_list"
# a failed install waits ten minutes and tries again, for ever: a warning, or 20 minutes, is a failure
"$edel" boot default-apps >/tmp/install 2>&1 & first=$!
i=0; while kill -0 $first 2>/dev/null; do
	i=$((i + 1))
	if grep -q '^warning' /tmp/install || [ $i -gt 1200 ]; then kill $first; tail -5 /tmp/install; echo "FAIL: edel boot default-apps did not install the apps"; exit 1; fi
	sleep 1
done
# the machine as it was a month ago: each app and its libraries on the build before
for id in $ids; do
	app=app/$id/x86_64/stable libs=runtime/$($f info --show-runtime $id)
	was=$(ostree --repo=$repo rev-parse $app^) wasl=$(ostree --repo=$repo cat $app^ /metadata | sed -n 's/^libs=//p')
	[ -n "$wasl" ] || wasl=$(ostree --repo=$repo rev-parse $libs^ 2>/dev/null || ostree --repo=$repo rev-parse $libs)
	$f update -y --noninteractive --commit=$was $app >/tmp/back.log 2>&1 && $f update -y --noninteractive --commit=$wasl $libs >>/tmp/back.log 2>&1 || { tail -3 /tmp/back.log; echo "FAIL: $id could not be put on the build before"; exit 1; }
	echo "$id $was $wasl $(draws $id)" >>/tmp/was
	person "flatpak run --command=sh $id -c 'echo then >\"\$XDG_DATA_HOME/edel-kept\"'" </dev/null >/dev/null 2>&1
done
# there is no newer system here: the apps follow whether or not `edel update` found one
"$edel" update /gone.img >/tmp/update 2>&1
if ! grep -q 'updating the default apps' /tmp/update || grep -q '^warning' /tmp/update; then tail -5 /tmp/update; echo "FAIL: edel update did not update the default apps"; exit 1; fi
while read -r id was wasl drew0 <&3; do
	in_app() { person "flatpak run --command=sh $id -c '$1'" </dev/null 2>/dev/null; }
	tip=$(ostree --repo=$repo rev-parse app/$id/x86_64/stable) ok=yes
	updated=no; [ "$(now $id)" = $tip ] && updated=yes
	kept=$(in_app 'cat "$XDG_DATA_HOME/edel-kept"'); drew=$(draws $id)
	in_app 'echo now >"$XDG_DATA_HOME/edel-kept"'
	[ "$updated $kept $drew" = "yes then yes" ] || ok=no
	if [ -z "$(ostree --repo=$repo cat $was /metadata | sed -n 's/^libs=//p')" ]; then
		echo "MONTH id=$id drew_before=$drew0 updated=$updated data=${kept:--} drew=$drew undo=unnamed ok=$ok"; continue
	fi
	all $id >/tmp/others
	undo=yes; "$edel" app undo-update $id >/tmp/undo.log 2>&1 || { undo=no; tail -3 /tmp/undo.log; }
	back=no; [ "$(now $id)" = $was ] && [ "$(now $(echo $id | tr - _).Libs)" = $wasl ] && back=yes
	others=same; all $id | cmp -s - /tmp/others || others=changed
	data=$(in_app 'cat "$XDG_DATA_HOME/edel-kept"')
	# the data the newer build wrote, as a person's own app has after its undo
	h=/home/person; newer=$h/$undo_in_home/$id/newer
	person "rm -rf $h/.var/app/$id && mv $newer $h/.var/app/$id"; newest=$(in_app 'cat "$XDG_DATA_HOME/edel-kept"')
	drewb=$(draws $id)
	[ "$undo $back $others $data $newest $drewb" = "yes yes same then now yes" ] || ok=no
	echo "MONTH id=$id drew_before=$drew0 updated=$updated data=${kept:--} drew=$drew undo=$undo back=$back others=$others data_back=${data:--} newer_data=${newest:--} drew_back=$drewb ok=$ok"
done 3</tmp/was
