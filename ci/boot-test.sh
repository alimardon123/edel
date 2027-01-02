#!/bin/sh
# Boots the one image (images/edel.toml) the way a real machine would (UEFI
# firmware, GRUB, slot A) with no screen (`-vga none`, so the machine has no
# graphics card and starts no desktop) and waits for the Edel OS login prompt
# on the serial console. The disk is opened in snapshot mode, so the tested
# image stays exactly as built. Then boots a copy of the disk made 3 GiB
# larger and checks that the data partition grew to fill it (roadmap M1.2).
# Then boots it once more with the virtual machine's clock set to 2020 and
# checks that edel-clock sets it from the network, so serial shows 2026 or
# later (roadmap M1.13). desktop-test.sh boots the same image with a screen.
# The image has no seed, so nobody can log in, and its serial console asks
# for the first person before the login prompt (M6.6b): the first boot
# answers over a serial socket with ci/serial.py, giving `ci` a fresh ssh
# key, and ci then logs in over ssh. The other boots stop at that question.
# The last boot is emulated on the oldest processor the newest platform
# level promises (M8.45), with no KVM.
set -eu
. ci/vm.sh

# boot LOG PATTERN IMAGE: boots IMAGE on virtio until PATTERN.
boot() {
	log_file=$1 boot_pattern=$2 image=$3
	run_vm "$log_file" "$boot_pattern" "${BOOT_TIMEOUT:-300}" -no-reboot -snapshot -vga none \
		-drive if=none,id=disk0,format=raw,file="$image" \
		-device virtio-blk-pci,drive=disk0,bootindex=0
	cat "$log_file"
	# A command that fails inside a menu entry has GRUB wait 10 s before the
	# kernel, which no budget sees, as they count from the kernel.
	if grep -qa 'Press any key to continue' "$log_file"; then
		echo "FAIL: GRUB printed an error and waited 10 s for a key before it started the kernel ($log_file); look for missing hardware in the header of grub.cfg, never in an entry (boot.rs)"
		exit 1
	fi
}

key=out/keys/boot-ssh
mkdir -p out/keys
rm -f "$key" "$key.pub"
ssh-keygen -q -t ed25519 -N '' -C ci@boot-test -f "$key"
console=out/boot-console.sock
rm -f out/boot.log "$console"
python3 ci/serial.py "$console" 'New username: =ci' 'ssh key instead): =' \
	"on one line: =$(cat "$key.pub")" >out/boot.log 2>&1 &
typist=$!
vm_console=$console vm_net=,hostfwd=tcp:127.0.0.1:2223-:22 keep_vm=1
boot out/boot.log 'edel login:' out/edel-x86_64.img
vm_console='' vm_net='' keep_vm=0
kill "$typist" 2>/dev/null || :
logged_in=''
if [ "$found" = 1 ]; then
	tries=0
	until logged_in=$(ssh -i "$key" -p 2223 -o BatchMode=yes -o ConnectTimeout=10 -o LogLevel=ERROR \
		-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null ci@127.0.0.1 \
		'id -un; id -Gn; edel settings get users.ci.admin' 2>out/boot-ssh.log); do
		tries=$((tries + 1))
		[ "$tries" -lt 10 ] || break
		sleep 3
	done
fi
stop_vm
if [ "$found" = 1 ]; then
	echo "ssh as ci: $logged_in"
	case $logged_in in
	ci*admin*true*) ;;
	*)
		cat out/boot-ssh.log 2>/dev/null || :
		echo "FAIL: the person the console made, ci, could not log in over ssh as an administrator"
		exit 1
		;;
	esac
fi
grep -q 'Nobody can log in to this computer yet' out/boot.log ||
	{ echo "FAIL: the seedless image's console did not ask for its first person"; exit 1; }
grep -q 'Done. ci logs in over ssh' out/boot.log ||
	{ echo "FAIL: the console did not say ci can log in"; exit 1; }
# Compressed memory on every machine (M7.15): edel-zram says the device is
# in /proc/swaps once swapon took it.
grep -q 'edel-zram: /dev/zram0 is in /proc/swaps' out/boot.log ||
	{ grep 'edel-zram' out/boot.log || :; echo "FAIL: the machine made no compressed memory (no /dev/zram0 in /proc/swaps)"; exit 1; }
# Huge pages go only to the programs that ask for them, so no app holds 2 MiB
# it never touched. This VM has too little memory for the kernel to give any;
# the one with a screen, below, has more.
grep -q 'edel-zram: huge pages: always madvise \[never\]' out/boot.log ||
	{ grep 'huge pages' out/boot.log || :; echo "FAIL: huge pages are switched on with 512 MiB of memory, which keeps some 50 MiB of it free for them"; exit 1; }
if [ "$found" = 1 ] && grep -q 'Welcome to Edel OS' out/boot.log &&
	grep -q 'edel update: slot A confirmed' out/boot.log &&
	grep -q 'edel-data: mounted /data' out/boot.log &&
	grep -q "edel-data: made this device's identity key" out/boot.log &&
	grep -q "Edel OS ${EDEL_VERSION:-0.1}, channel " out/boot.log &&
	grep -q 'Starting sshd' out/boot.log &&
	grep -q 'Generating ed25519 SSH host key' out/boot.log &&
	! grep -q 'generating new host keys' out/boot.log &&
	grep -q 'edel guard: using the hardware watchdog' out/boot.log &&
	grep -q 'edel guard: this machine has no screen' out/boot.log &&
	! grep -q 'Starting greetd' out/boot.log &&
	! grep -q 'Starting edel-firewall' out/boot.log; then
	echo "PASS: slot A of the one image booted Edel OS ${EDEL_VERSION:-0.1} with no screen and started no desktop, mounted /data, made this device's identity key, made only an ed25519 host key, started sshd, guarded the boot with the hardware watchdog and was confirmed; its console asked for the first person, made ci an administrator with the key typed there, reached the login prompt in ${waited}s, and ci logged in over ssh"
else
	echo "FAIL: no confirmed boot of Edel OS ${EDEL_VERSION:-0.1} to the login prompt with /data mounted"
	exit 1
fi

grown=out/grown.img
cp --sparse=always out/edel-x86_64.img "$grown"
truncate -s +3G "$grown"
boot out/boot-grown.log 'New username: ' "$grown"
rm -f "$grown"
# With no screen, ssh is on by default (images/edel.toml's headless), so a
# seeded server is reachable without services.ssh; this boot typed nothing.
grep -q 'Starting sshd' out/boot-grown.log ||
	{ echo "FAIL: the one image with no screen did not start sshd by itself"; exit 1; }
# busybox df -m: Filesystem 1M-blocks Used Available Use% Mounted on
size=$(tr -d '\r' <out/boot-grown.log | awk '$NF == "/data" && $2 ~ /^[0-9]+$/ { print $2 }' | tail -n 1)
if [ "$found" = 1 ] && [ "${size:-0}" -gt 2048 ]; then
	echo "PASS: on a disk 3 GiB larger, /data grew to ${size} MiB"
else
	echo "FAIL: /data did not grow past 2048 MiB (saw '${size:-nothing}')"
	exit 1
fi
# The image holds no slot B (crates/edel/src/boot.rs): a disk just its
# size starts without one, and a bigger disk gets it on its first boot.
if grep -q 'edel-data: this disk has no room for slot B' out/boot.log &&
	grep -q 'edel-data: making slot B at the end of the disk' out/boot-grown.log &&
	! grep -q 'warning: could not make slot B' out/boot-grown.log; then
	echo "PASS: the image started without slot B at its own size, and made slot B on its first boot on a bigger disk"
else
	echo "FAIL: expected 'edel-data: this disk has no room for slot B' in out/boot.log and 'edel-data: making slot B at the end of the disk' in out/boot-grown.log"
	grep 'slot B' out/boot.log out/boot-grown.log
	exit 1
fi

# A machine with a screen whose desktop never starts (on 2026-12-10 a
# VirtualBox machine's software renderer crashed): with no earlier version
# to go back to, the guard does not restart it again and again but goes on
# without the desktop, so the console asks for the first person. A copy of
# the disk whose slot A waits for a desktop health nothing writes, with a
# short timeout, boots with a graphics card; the test answers as a person
# does, with a password, then logs in on the console with it, as nobody
# had before this test (the first boot above gives an ssh key).
screen_disk=out/boot-screen.img screen_slot=out/boot-screen-slot.ext4
cp --sparse=always out/edel-x86_64.img "$screen_disk"
partition_out "$screen_disk" 2 "$screen_slot" ||
	{ echo "FAIL: the one image has no slot A"; exit 1; }
debugfs -R 'cat /usr/lib/os-release' "$screen_slot" 2>/dev/null |
	sed 's/^EDEL_HEALTH="\(.*\)"$/EDEL_HEALTH="\1 ci-never"\nEDEL_HEALTH_SCREEN="ci-never"/; s/^EDEL_HEALTH_TIMEOUT=.*/EDEL_HEALTH_TIMEOUT=60/' >out/boot-screen-os-release
grep -q '^EDEL_HEALTH_SCREEN="ci-never"$' out/boot-screen-os-release ||
	{ echo "FAIL: slot A's os-release has no EDEL_HEALTH line to add the desktop's to"; exit 1; }
slot_room "$screen_slot"
printf '%s\n' 'rm /usr/lib/os-release' 'write out/boot-screen-os-release /usr/lib/os-release' \
	'sif /usr/lib/os-release mode 0100644' 'sif /usr/lib/os-release uid 0' 'sif /usr/lib/os-release gid 0' |
	debugfs -w -f - "$screen_slot" >/dev/null 2>&1
debugfs -R 'cat /usr/lib/os-release' "$screen_slot" 2>/dev/null | grep -q '^EDEL_HEALTH_TIMEOUT=60$' ||
	{ echo "FAIL: could not write the test's os-release into slot A"; exit 1; }
seal_slot "$screen_slot" || { echo "FAIL: could not seal slot A again"; exit 1; }
partition_in "$screen_slot" "$screen_disk" 2
rm -f "$screen_slot" out/boot-screen-os-release
console=out/boot-screen-console.sock
rm -f out/boot-screen.log "$console"
python3 ci/serial.py "$console" 'New username: =ci' 'ssh key instead): =edel-ci-tty' \
	'again: =edel-ci-tty' 'edel login: =ci' 'Password: =edel-ci-tty' \
	'$ =echo SCREEN""-TEST: $(id -un) $(id -Gn) $(ls /etc/runlevels/default | tr "\n" " ") in-front-$(cat /sys/class/tty/tty0/active)' >out/boot-screen.log 2>&1 &
typist=$!
vm_console=$console
run_vm out/boot-screen.log 'SCREEN-TEST: [a-z]' "${BOOT_TIMEOUT:-300}" -no-reboot -m 1536 -vga std \
	-drive if=none,id=disk0,format=raw,file="$screen_disk" \
	-device virtio-blk-pci,drive=disk0,bootindex=0
vm_console=''
kill "$typist" 2>/dev/null || :
rm -f "$screen_disk"
cat out/boot-screen.log
grep -q 'edel-zram: huge pages: always \[madvise\] never' out/boot-screen.log ||
	{ echo "FAIL: the kernel gives huge pages to programs that did not ask"; exit 1; }
said=$(tr -d '\r' <out/boot-screen.log | sed -n 's/.*\(SCREEN-TEST: [a-z]\)/\1/p' | tail -n 1)
if [ "$found" = 1 ] &&
	grep -q 'edel guard: the desktop did not start in 60 s, and there is no earlier version to go back to' out/boot-screen.log &&
	grep -q 'edel update: slot A confirmed' out/boot-screen.log &&
	grep -q 'The desktop could not start, so Edel OS shows this text screen instead' out/boot-screen.log &&
	! grep -q 'shows this text screen instead' out/boot.log &&
	grep -q 'Done. Log in below: type ci at the login prompt' out/boot-screen.log &&
	! grep -q 'restarts the computer\|restarting the computer now' out/boot-screen.log &&
	echo "$said" | grep -q '^SCREEN-TEST: ci .*admin.* in-front-tty1$' &&
	! echo "$said" | grep -qw 'greetd\|sshd'; then
	echo "PASS: with a screen whose desktop never started and no earlier version, the guard went on without the desktop instead of restarting, the console said that the desktop could not start and asked for the first person, and ci logged in on the console with the password typed there ($said)"
else
	echo "FAIL: with a desktop that never starts, expected the guard to go on without it, the console to say so (and the machine with no screen not to) and make ci with a password, and ci to log in there as an administrator, with neither greetd nor sshd left on and the text console in front (in-front-tty1), not the login screen's empty one (saw '${said:-no SCREEN-TEST line}')"
	exit 1
fi

# A machine with no serial port, as most laptops and a VirtualBox machine
# with its port off (2026-12-10): the kernel made the port GRUB could not
# find the console all the same, the boot's services stalled writing to
# it, the guard restarted the machine until no try was left, and the safe
# start's /etc stayed read-only. Now GRUB names the port only where it
# finds one. With no port there is no log to read: the machine must still
# be running after the guard's 120 s (-no-reboot ends QEMU at a restart),
# and its data partition must hold /etc's layer and /var.
noserial=out/boot-noserial.img
cp --sparse=always out/edel-x86_64.img "$noserial"
# The screen is watched too (M8.97): GRUB's picture, the start screen's
# background, must come before the start screen's ring, and from then on
# until the desktop shows, no words may show, GRUB's or a service's, and the
# screen may be black only while the compositor takes it over: at most
# most_dark screendumps, about a tenth of a second each. The picture's
# bottom left is the backdrop's deep colour.
most_dark=10
picture=out/boot-picture
rm -rf "$picture"
mkdir -p "$picture"
export QMP="$picture/qmp.sock"
(
	n=100
	while [ "$n" -lt 180 ]; do
		python3 ci/qmp.py screendump "$picture/$n.png" 2>/dev/null && n=$((n + 1))
		sleep 0.1
		kill -0 $$ 2>/dev/null || exit 0
	done
) &
watcher=$!
vm_serial=none
run_vm out/boot-noserial.log 'never written' 200 -no-reboot -m 1536 -vga std \
	-qmp unix:"$QMP",server=on,wait=off \
	-drive if=none,id=disk0,format=raw,file="$noserial" \
	-device virtio-blk-pci,drive=disk0,bootindex=0
vm_serial=''
kill "$watcher" 2>/dev/null || :
deep=$(awk '/^\[/ { here = ($1 == "[colour]") } here && $1 == "lock_backdrop_deep" { print substr($3, 3, 6); exit }' design/tokens.toml)
[ -n "$deep" ] || { echo "FAIL: design/tokens.toml names no lock_backdrop_deep"; exit 1; }
first='' last='' ring='' seen=0 dark=0 other='' words=0 wordy=''
before=''
for shot in "$picture"/*.png; do
	[ -f "$shot" ] || continue
	# Most screendumps equal the one before, and reading one takes a while.
	if [ -z "$before" ] || ! cmp -s "$before" "$shot"; then
		size=$(python3 ci/qmp.py size "$shot")
		corner=$(python3 ci/qmp.py pixel "$shot" 4 $((${size#* } - 4)))
		# Words at the top left, beside the text cursor: a text screen's
		# grey over the picture, any colour at all on black.
		text=none
		case $corner in
		"$deep") text=$(python3 ci/qmp.py where "$shot" 40 0 300 60 a8a8a8) ;;
		000000)
			text=$(python3 ci/qmp.py uniform "$shot" 40 0 300 60)
			[ "$text" != 'uniform 000000' ] || text=none
			;;
		esac
	fi
	before=$shot
	if [ "$corner" = "$deep" ]; then
		[ -n "$first" ] || first=$shot
		last=$shot seen=$((seen + 1))
	elif [ -n "$first" ]; then
		[ -n "$other" ] || other="$corner in ${shot##*/}"
		[ "$corner" = 000000 ] || continue
		dark=$((dark + 1))
	else
		continue
	fi
	[ "$text" = none ] || {
		words=$((words + 1)) wordy="$wordy ${shot##*/}"
		cp "$shot" out/boot-picture-words.png
	}
done
if [ -n "$first" ]; then
	middle=$(python3 ci/qmp.py size "$first")
	ring=$(python3 ci/qmp.py where "$first" $((${middle% *} / 2 - 40)) $((${middle#* } / 2 - 40)) 80 80 "$(awk '/^\[/ { here = ($1 == "[colour]") } here && $1 == "backdrop_text" { print substr($3, 3, 6); exit }' design/tokens.toml)")
	cp "$first" out/boot-picture-first.png
	echo "GRUB's picture: first in ${first##*/}, seen in $seen screendumps up to ${last##*/}, $dark black ones after it${other:+, first other colour $other}; the ring in the first: $ring"
fi
if [ -n "$first" ] && [ "$ring" = none ] && [ "$words" = 0 ] && [ "$dark" -le "$most_dark" ]; then
	echo "PASS: with no serial port the screen showed GRUB's picture before the start screen's ring, then no words until the desktop, and was black in $dark screendumps, $most_dark at most (boot-picture-first.png)"
else
	echo "FAIL: with no serial port, expected GRUB's picture on the screen before the start screen's ring, then no words until the desktop (GRUB's 'Press any key', a 10 s wait, or a service's; boot-picture-words.png) and at most $most_dark black screendumps (first: ${first:-none}, the ring in it: ${ring:-none}, with words: $words$wordy, black: $dark)"
	exit 1
fi
rm -rf "$picture"
partition_out "$noserial" 4 out/boot-noserial-data.ext4 ||
	{ echo "FAIL: the disk with no serial port has no data partition"; exit 1; }
rm -f "$noserial"
# QEMU was stopped, not shut down: e2fsck replays the journal first.
e2fsck -fy out/boot-noserial-data.ext4 >/dev/null 2>&1 || :
data_root=$(debugfs -R 'ls -p /' out/boot-noserial-data.ext4 2>/dev/null | cut -d/ -f6 | tr '\n' ' ')
etc_layer=$(debugfs -R 'ls -p /etc' out/boot-noserial-data.ext4 2>/dev/null | cut -d/ -f6 | tr '\n' ' ')
rm -f out/boot-noserial-data.ext4
if [ "$waited" -ge 200 ] && echo " $data_root " | grep -q ' var ' && echo " $etc_layer " | grep -q ' upper '; then
	echo "PASS: with no serial port and a screen, the machine ran 200 s without a restart, and its data partition holds /etc's layer and /var"
else
	echo "FAIL: with no serial port, expected the machine to run 200 s without a restart (it ran ${waited} s) with /etc's layer and /var on its data partition (saw '${data_root}' at the top and '${etc_layer}' in etc)"
	exit 1
fi

# A machine whose clock battery died starts in the past. edel-clock runs in
# the background once the network is up (QEMU's user network reaches the
# runner's), after the login prompt, so wait for its whole line (it ends with the earlier
# time), not the prompt.
run_vm out/boot-clock.log 'edel-clock: .*(it said [0-9: -]* UTC\)|check the network)' "${BOOT_TIMEOUT:-300}" -no-reboot -snapshot \
	-vga none -rtc base=2020-01-01 \
	-drive if=none,id=disk0,format=raw,file=out/edel-x86_64.img \
	-device virtio-blk-pci,drive=disk0,bootindex=0
cat out/boot-clock.log
clock_line=$(tr -d '\r' <out/boot-clock.log | grep 'edel-clock: ' | tail -n 1 || true)
# The year 2026 or later: 2026 to 2099.
if [ "$found" = 1 ] &&
	echo "$clock_line" | grep -qE 'edel-clock: set the clock from .*: 20(2[6-9]|[3-9][0-9])-[0-9][0-9]-[0-9][0-9] '; then
	echo "PASS: with the clock set to 2020, edel-clock set it from the network in ${waited}s: ${clock_line}"
else
	echo "FAIL: expected a line 'edel-clock: set the clock from SERVER: YYYY-MM-DD HH:MM UTC' with a year of 2026 or later on serial within ${BOOT_TIMEOUT:-300}s after booting with -rtc base=2020-01-01, saw '${clock_line:-no edel-clock line}'"
	exit 1
fi

# The level's oldest processor (M8.45): one boot under emulation, as KVM
# hands the guest the runner's newer instructions, on the QEMU model the
# newest platform level names for x86_64, which has only the instructions
# the level promises, to the question for the first person. A package
# built for a newer processor stops there with an illegal instruction.
# The guest's clock counts the instructions it ran (-icount), not the
# runner's time: on 2026-11-09 the runner stalled one emulated processor
# for 23 s while the clock ran on, and the kernel's soft lockup watchdog
# stopped a boot that had passed in 89 s the day before on the same
# kernel. A real hang still runs into the timeout.
level_file=$(ls platform/level-*.toml | sort -V | tail -n 1)
model=$(awk '/^\[\[/ { arch = "" } /^arch = / { arch = $3 } /^qemu = / && arch == "\"x86_64\"" { gsub(/"/, "", $3); print $3 }' "$level_file")
[ -n "$model" ] || { echo "FAIL: $level_file names no QEMU model for x86_64's processor floor"; exit 1; }
kept_accel=$accel
accel=tcg
run_vm out/boot-oldest-cpu.log 'New username: ' "${OLDEST_CPU_TIMEOUT:-1200}" -no-reboot -snapshot -vga none -cpu "$model" -icount shift=auto \
	-drive if=none,id=disk0,format=raw,file=out/edel-x86_64.img \
	-device virtio-blk-pci,drive=disk0,bootindex=0
accel=$kept_accel
if [ "$found" = 1 ] && ! grep -qi 'illegal instruction\|invalid opcode' out/boot-oldest-cpu.log; then
	echo "PASS: emulated on $model, the oldest processor $level_file promises, the image reached the question for the first person in ${waited}s"
else
	cat out/boot-oldest-cpu.log
	echo "FAIL: emulated on $model, the oldest processor $level_file promises, the image did not reach the question for the first person within ${OLDEST_CPU_TIMEOUT:-1200}s, or something stopped on an instruction that processor lacks"
	exit 1
fi
