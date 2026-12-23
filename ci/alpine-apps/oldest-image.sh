#!/bin/sh
# sh ci/alpine-apps/oldest-image.sh DIR (M10.16, from oldest.sh after its own runs): do the old builds
# in DIR (oldest.sh's repo, list.txt and then.txt) still run on the whole newest system? Boots main's
# newest desktop image (GH_TOKEN; EDEL_IMAGE names a gzipped one instead) as a USB stick, whose live
# session starts by itself, and there installs each app as that person and opens it on the session's
# own compositor, D-Bus and portals. The machine has no network, so the default apps' own
# installation does not run beside it. An app that drew in its own time must draw there (oldest.sh's
# judge names the Wayland interfaces it misses). Into the slot it writes one file, the service
# ci/alpine-apps/edel-oldest, with debugfs, and seals the slot again; the apps come on a second disk.
# Writes DIR/image.txt (RESULT lines), DIR/image-verdict.txt and DIR/image.log (the serial console).
set -eu
cd "$(dirname "$0")/../.."
. ci/vm.sh
fail() { echo "FAIL: oldest-image.sh: $*"; exit 1; }
dir=$1 disk=$1/stick.img slot=$1/slot.ext4 apps=$1/apps.ext4
gz=${EDEL_IMAGE:-}
if [ -z "$gz" ]; then gz=$dir/edel.img.gz; main_image "$gz" || fail "no desktop image of main could be read (GH_TOKEN)"; fi
trap 'rm -rf "$disk" "$slot" "$apps" "$dir/apps" "$dir/edel.img.gz"' EXIT
gunzip -c "$gz" | dd of="$disk" bs=4M conv=sparse status=none
truncate -s +8G "$disk"
partition_out "$disk" 2 "$slot" || fail "the image has no slot A"
echo "IMAGE version=$(debugfs -R 'cat /usr/lib/os-release' "$slot" 2>/dev/null | sed -n 's/^VERSION_ID="\{0,1\}\([^"]*\)"\{0,1\}$/\1/p')"
debugfs -w -f - "$slot" >/dev/null 2>&1 <<-EOF
	write ci/alpine-apps/edel-oldest /etc/init.d/edel-oldest
	sif /etc/init.d/edel-oldest mode 0100755
	sif /etc/init.d/edel-oldest uid 0
	sif /etc/init.d/edel-oldest gid 0
	symlink /etc/runlevels/default/edel-oldest /etc/init.d/edel-oldest
EOF
debugfs -R 'stat /etc/init.d/edel-oldest' "$slot" 2>/dev/null | grep -q 'Mode: *0755' || fail "the service could not be written into slot A"
seal_slot "$slot" || fail "slot A could not be sealed again"
partition_in "$slot" "$disk" 2; rm -f "$slot"
# the apps' disk, the machine's one virtio disk
mkdir -p "$dir/apps/ci"; cp -r ci/alpine-apps "$dir/apps/ci/"; cp "$dir/list.txt" "$dir/apps/"
cp -al "$dir/repo" "$dir/apps/repo" 2>/dev/null || { rm -rf "$dir/apps/repo"; cp -r "$dir/repo" "$dir/apps/repo"; } || fail "the apps' store could not be copied"
truncate -s "$(($(du -sm "$dir/apps" | cut -f1) * 5 / 4 + 200))M" "$apps"
mkfs.ext4 -q -N $(($(find "$dir/apps" | wc -l) + 2000)) -d "$dir/apps" "$apps" || fail "no disk of the apps"
rm -rf "$dir/apps"
log=$dir/image.log
keep_vm=1 vm_net=,restrict=on
run_vm "$log" 'OLDEST: (started|FAIL)' "${OLDEST_BOOT_TIMEOUT:-300}" -m 4096 -vga std ${VM_CPU:+-cpu "$VM_CPU"} \
	-device qemu-xhci,id=xhci -drive if=none,id=stick,format=raw,file="$disk" -device usb-storage,bus=xhci.0,drive=stick,removable=on,bootindex=0 \
	-drive if=none,id=apps,format=raw,readonly=on,file="$apps" -device virtio-blk-pci,drive=apps
[ "$found" = 1 ] || { tail -40 "$log"; fail "the live session did not start"; }
# a key now and then, as a person gives: an idle session locks, dims and sleeps
i=0; until grep -qE 'OLDEST: (done|FAIL)' "$log" || [ $i -ge "${OLDEST_TIMEOUT:-1500}" ] || ! kill -0 "$qemu" 2>/dev/null; do
	[ $((i % 60)) != 0 ] || python3 -I -c 'import socket, sys, time; s = socket.socket(socket.AF_UNIX); s.connect(sys.argv[1]); s.sendall(b"sendkey shift\n"); time.sleep(1)' "$monitor" || true
	sleep 5; i=$((i + 5))
done
stop_vm
tr -d '\r' <"$log" | grep -a '^RESULT ' >"$dir/image.txt" || true
grep -qa 'OLDEST: done' "$log" || { tail -40 "$log"; fail "the apps' run did not end"; }
[ "$(wc -l <"$dir/image.txt")" = "$(grep -c '^APP .* command=' "$dir/list.txt")" ] || { tail -40 "$log"; fail "not every app was run"; }
sh ci/alpine-apps/oldest.sh --judge "$dir/then.txt" "$dir/image.txt" >"$dir/image-verdict.txt" || { cat "$dir/image-verdict.txt"; exit 1; }
cat "$dir/image-verdict.txt"
echo "PASS: every old build that drew in its own time draws in the newest image's live session"
