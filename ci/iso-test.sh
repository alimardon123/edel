#!/bin/sh
# iso-test.sh (roadmap M8.95): the ISO, out/edel-x86_64.iso, which
# images/edel.toml writes beside its disk, started three ways:
#
#   cd       as a DVD with a screen and no disk: the live person logs in,
#            /data is in memory, and the guard confirms nothing and never
#            restarts the machine
#   install  as a DVD with no screen and a blank disk: the console makes
#            the first person, who installs onto the disk with edel install,
#            and the disk then starts alone with slot A confirmed
#   ventoy   as one file on a stick that Ventoy's own Ventoy2Disk.sh made,
#            as people keep several systems on one stick: the same as cd
#
#   sh ci/iso-test.sh [cd|install|ventoy]...   all three when none is named
#
# The ventoy case needs root (sudo) for the loop device Ventoy2Disk.sh
# writes, its parted, mtools and dosfstools, and the network for Ventoy's
# release, checked by its sha256.
# Logs in out/iso-test/.
set -u
. ci/vm.sh
. ci/names.sh

iso=out/edel-x86_64.iso
dir=out/iso-test
mkdir -p "$dir"
[ -f "$iso" ] || { echo "FAIL: $iso is missing; ci/build.sh writes it"; exit 1; }
cases=${*:-cd install ventoy}
failed=0

# Ventoy's release the stick is made with, and its sha256 from Ventoy's
# own sha256.txt.
ventoy_version=1.1.19
ventoy_sha256=7eaa775fc5ecaef75ee81b5f0e98c976560db8e1d4032190ea8d70144da1e4a9

fail() {
	echo "FAIL: $*"
	failed=1
}

# live_lines LOG WHAT: the lines every live start from the ISO must show.
live_lines() {
	log=$1 what=$2
	missing=''
	for line in 'edel-data: started from the ISO, so /data is in memory' \
		'edel boot live: started from the ISO, so live logs in by itself' \
		'edel guard: this system runs from an ISO, which has one system, so there is nothing to confirm'; do
		grep -qF "$line" "$log" || missing="$missing [$line]"
	done
	if [ "$found" = 1 ] && [ -z "$missing" ] && ! grep -q 'restarting the computer now\|health not reached' "$log"; then
		echo "PASS: $what started live from the ISO, with /data in memory, the live person logged in and nothing to confirm"
	else
		cat "$log"
		fail "$what: expected the live start's lines (missing:${missing:- none}), its Started in line and no restart"
	fi
}

for case in $cases; do
	case "$case" in
	cd)
		run_vm "$dir/cd.log" 'Started in [0-9.]+ s' "${ISO_TEST_TIMEOUT:-400}" -no-reboot -m 2048 -smp 2 -vga std \
			-device virtio-scsi-pci,id=scsi \
			-drive if=none,id=cd,media=cdrom,readonly=on,file="$iso" \
			-device scsi-cd,bus=scsi.0,drive=cd,bootindex=0
		live_lines "$dir/cd.log" "the ISO as a DVD"
		;;
	install)
		target=$dir/target.img
		rm -f "$target"
		truncate -s 12G "$target"
		console=$dir/install.sock
		rm -f "$console"
		# The settings file the new machine starts with, and the install,
		# typed at the console as the first person, who is an administrator.
		# The last pair keeps the typist reading while the install runs,
		# which says nothing for longer than its 30 s of quiet.
		SERIAL_TIMEOUT="${ISO_INSTALL_TIMEOUT:-900}" python3 ci/serial.py "$console" 'New username: =ci' 'ssh key instead): =edel-iso-test' \
			'again: =edel-iso-test' 'edel login: =ci' 'Password: =edel-iso-test' \
			'$ =printf '"'"'format = 1\n[network]\nhostname = "from-iso"\n'"'"' >/tmp/iso.toml; echo edel-iso-test | doas edel install /dev/vda --settings /tmp/iso.toml --yes --no-encrypt --password-stdin; echo ISO""-INSTALL: $?' \
			'ISO-INSTALL: =' >"$dir/install.log" 2>&1 &
		typist=$!
		vm_console=$console
		run_vm "$dir/install.log" 'ISO-INSTALL: [0-9]' "${ISO_INSTALL_TIMEOUT:-900}" -no-reboot -m 1536 -vga none \
			-device virtio-scsi-pci,id=scsi \
			-drive if=none,id=cd,media=cdrom,readonly=on,file="$iso" \
			-device scsi-cd,bus=scsi.0,drive=cd,bootindex=0 \
			-drive if=none,id=disk0,format=raw,file="$target",detect-zeroes=unmap \
			-device virtio-blk-pci,drive=disk0
		vm_console=''
		kill "$typist" 2>/dev/null || :
		if [ "$found" = 1 ] && tr -d '\r' <"$dir/install.log" | grep -q '^ISO-INSTALL: 0'; then
			run_vm "$dir/installed.log" 'slot A confirmed' "${ISO_TEST_TIMEOUT:-400}" -no-reboot -m 1536 -vga none \
				-drive if=none,id=disk0,format=raw,file="$target" \
				-device virtio-blk-pci,drive=disk0,bootindex=0
			if [ "$found" = 1 ] && grep -q 'network.hostname: set to from-iso' "$dir/installed.log"; then
				echo "PASS: edel install from the ISO wrote a disk that starts alone, slot A confirmed, with the settings file it was given"
			else
				cat "$dir/installed.log"
				fail "the disk installed from the ISO did not start alone to slot A confirmed with hostname from-iso"
			fi
		else
			cat "$dir/install.log"
			fail "edel install from the ISO did not end with status 0"
		fi
		rm -f "$target" "$console"
		;;
	ventoy)
		tarball=$dir/ventoy.tar.gz
		[ -f "$tarball" ] || curl -fsSL -o "$tarball" \
			"https://github.com/ventoy/Ventoy/releases/download/v$ventoy_version/ventoy-$ventoy_version-linux.tar.gz"
		if ! echo "$ventoy_sha256  $tarball" | sha256sum -c - >/dev/null 2>&1; then
			fail "Ventoy $ventoy_version could not be fetched, or its sha256 differs"
			continue
		fi
		rm -rf "$dir/ventoy"
		mkdir -p "$dir/ventoy"
		tar -xzf "$tarball" -C "$dir/ventoy"
		stick=$dir/ventoy-stick.img
		rm -f "$stick"
		truncate -s 4G "$stick"
		loop=$(sudo losetup -P -f --show "$stick")
		# Ventoy's installer asks twice; GPT, as a UEFI machine starts it.
		(cd "$dir/ventoy/ventoy-$ventoy_version" && printf 'y\ny\n' | sudo sh Ventoy2Disk.sh -I -g "$loop") >"$dir/ventoy-install.log" 2>&1 ||
			{ cat "$dir/ventoy-install.log"; }
		# Ventoy keeps its systems on the first partition, exFAT as made,
		# and takes FAT32 too, which mtools writes with no mount, so the
		# runner's kernel needs no exFAT (the ISO is under FAT32's 4 GiB).
		# It starts the one ISO by itself after 3 s, as a person would
		# choose it in its menu, with no second menu, which waits for a key
		# (ventoy/ventoy.json).
		printf '{"control": [{"VTOY_MENU_TIMEOUT": "3"}, {"VTOY_DEFAULT_IMAGE": "/%s"}, {"VTOY_SECONDARY_BOOT_MENU": "0"}]}\n' "$(basename "$iso")" >"$dir/ventoy.json"
		if sudo mkfs.vfat -F 32 -n VENTOY "${loop}p1" >/dev/null &&
			sudo mmd -i "${loop}p1" ::/ventoy &&
			sudo mcopy -i "${loop}p1" "$dir/ventoy.json" ::/ventoy/ventoy.json &&
			sudo mcopy -i "${loop}p1" "$iso" "::/$(basename "$iso")"; then
			:
		else
			cat "$dir/ventoy-install.log"
			fail "the ISO could not be copied onto the first partition of the stick Ventoy2Disk.sh made"
		fi
		sudo losetup -d "$loop"
		run_vm "$dir/ventoy.log" 'Started in [0-9.]+ s' "${ISO_TEST_TIMEOUT:-400}" -no-reboot -m 2048 -smp 2 -vga std \
			-device qemu-xhci,id=xhci \
			-drive if=none,id=stick,format=raw,file="$stick" \
			-device usb-storage,bus=xhci.0,drive=stick,removable=on,bootindex=0
		live_lines "$dir/ventoy.log" "the ISO as a file on a Ventoy stick"
		rm -f "$stick"
		;;
	*)
		echo "iso-test.sh: unknown case $case; give cd, install or ventoy" >&2
		exit 2
		;;
	esac
done
exit "$failed"
