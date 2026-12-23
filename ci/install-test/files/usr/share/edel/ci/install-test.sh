#!/bin/sh
# Test only (roadmap M2.4), run by the edel-install-test service. On the
# live image, with a blank second disk /dev/vdb: once the running slot is
# confirmed, `edel install` without --yes must show its plan, exit 3 and
# leave the disk as it was; with --yes it installs. The installed system
# runs this too, from its copy of the slot, and only reports its ssh host
# key, which must differ from the live image's. With a third disk /dev/vdc
# and a second serial port, `edel install` with no arguments installs on it
# from the answers typed there (M6.6b), its data encrypted (M8.2) and
# on btrfs (Protect your files, M8.81). With a fourth disk /dev/vdd, edel
# install --online installs the newer release the host serves (M8.17b),
# and its data partition shows the add-on fetched to be tried.
# M8.82: on that protected disk, the first start (with ali) tests the
# homes' history as ali through su, then asks a factory reset, which
# restarts the machine; the start after finds no ali, waits for the trash
# to go and reports that.
# M8.84: before that reset, the same start tests a backup disk: the USB disk
# the host attaches is made one, sent a whole point, a change, and a 96 MiB
# send that this script pulls the disk out of mid-way (its authorized file,
# 0 to pull, 1 to plug back in); the disk then comes back and the plug-in
# trigger sends by itself. The host watches the lines.
# M8.84c: the start after the reset, with nobody's account, brings everyone
# back from that disk with edel backup restore-machine, first with a wrong
# passphrase and with a write of /etc/passwd that fails, and restarts; the
# restored computer's first send takes the disk over; the last start says the
# people again, which the host compares, goes on with that disk, and must
# refuse it once it names another computer.

. /usr/share/edel/places.sh

say() {
	echo "INSTALL-TEST: $*" >/dev/console
}

# failed MESSAGE: says it, so the host stops at the FAIL line.
failed() {
	say "FAIL: $*"
	exit 1
}

# as_ali COMMAND: runs COMMAND as ali, through su, with its own home.
as_ali() {
	su -c "$1" ali
}

# point: takes a point of the history as root and prints its name. A
# point taken this second, or one the start's own run holds the lock for,
# gives the same name again, so it waits a second and tries again, 30
# times at most.
point() {
	before=$(/usr/bin/edel backup list 2>/dev/null | head -n 1)
	tries=0
	while [ "$tries" -lt 30 ]; do
		/usr/bin/edel backup now >/dev/null 2>&1
		after=$(/usr/bin/edel backup list 2>/dev/null | head -n 1)
		if [ "$after" != "$before" ]; then
			echo "$after"
			return 0
		fi
		tries=$((tries + 1))
		sleep 1
	done
	return 1
}

# send_now: edel backup send as root, again while a backup holds the lock
# (the hourly job may, at its hour, M8.84), 30 times at most; prints what
# it said, false when it never sent.
send_now() {
	tries=0
	while [ "$tries" -lt 30 ]; do
		out=$(/usr/bin/edel backup send 2>&1) || {
			echo "$out"
			return 1
		}
		case $out in
		*"is being made now"*)
			tries=$((tries + 1))
			sleep 1
			;;
		*)
			echo "$out"
			return 0
			;;
		esac
	done
	return 1
}

# usb_device NAME: the sysfs folder of the USB device a disk (NAME, as sda)
# is on; its authorized file takes the device off the bus and puts it back.
usb_device() {
	p=$(readlink -f "/sys/block/$1/device") || return 1
	while [ -n "$p" ] && [ "$p" != / ]; do
		case $(basename "$p") in
		*:*) ;; # an interface, such as 1-1:1.0, not the device
		[0-9]*-[0-9.]*)
			if [ -f "$p/authorized" ]; then
				echo "$p"
				return 0
			fi
			;;
		esac
		p=$(dirname "$p")
	done
	return 1
}

# backup_disk_test: the backup disk of the protected install (M8.84,
# ADR-013). The host's 2 GiB USB disk is listed, made the backup disk (the
# first point goes whole), then a change goes as a point of its own under
# 8 MiB from its parent; a 96 MiB send is pulled out mid-way and sent
# again when the disk is plugged back in. The disk is then opened read-only
# with its key: every point received and read-only, the marker ali's.
backup_disk_test() {
	mount_point="$run_dir/backup-disk"
	pins="$data_dir/history-pins"
	check_dir="$run_dir/backup-check"
	send_log=$run_dir/backup-send.log
	send_rc=$run_dir/backup-send.rc
	as_ali 'dd if=/dev/urandom of=/home/ali/backup-first.bin bs=1M count=64 2>/dev/null' ||
		failed "could not make the 64 MiB file as ali"

	listed=$(/usr/bin/edel backup disk list 2>&1)
	case $listed in
	/dev/sda*) say "backup disk listed /dev/sda" ;;
	*) failed "edel backup disk list does not name /dev/sda: $listed" ;;
	esac
	# Little waits in memory for a USB disk (features/udev's own rule), so
	# a restart never waits minutes for a slow stick. The kernel keeps the
	# cap as a share of memory, so it reads back a little off 64 MiB.
	strict=$(cat /sys/block/sda/bdi/strict_limit) cap=$(($(cat /sys/block/sda/bdi/max_bytes) / 1048576))
	[ "$strict" = 1 ] && [ "$cap" -ge 56 ] && [ "$cap" -le 72 ] ||
		failed "up to $cap MiB may wait in memory for the USB disk /dev/sda, strict $strict, not 64 MiB, strict 1"
	say "usb disk cap $cap MiB"

	made=$(echo edel-ci-backup | /usr/bin/edel backup disk make /dev/sda --yes 2>&1) ||
		failed "edel backup disk make /dev/sda refused: $made"
	case $made in
	*"MiB, everything)"*) say "backup disk made, sent everything" ;;
	*) failed "the first send did not send everything: $made" ;;
	esac
	key=$(ls "$backup_keys"/*.key) || failed "edel backup disk make kept no key file"
	uuid=$(basename "$key" .key)

	# A change: one small file and a point, sent from the point before.
	as_ali 'echo backup-marker >/home/ali/marker-backup.txt' || failed "could not write the marker as ali"
	point >/dev/null || failed "edel backup now took no point for the marker"
	inc=$(send_now) || failed "edel backup send did not send the change: $inc"
	case $inc in
	*"from "[0-9][0-9][0-9][0-9]-*) ;;
	*) failed "the change was not sent from its parent point: $inc" ;;
	esac
	inc_mib=$(echo "$inc" | sed -n 's/.*(\([0-9][0-9]*\) MiB.*/\1/p')
	[ -n "$inc_mib" ] && [ "$inc_mib" -lt 8 ] || failed "the change was not under 8 MiB: $inc"
	say "backup incremental $inc_mib MiB from parent"
	sent=$(echo "$inc" | sed -n 's/^sent \([^ ]*\) to the backup disk.*/\1/p')

	# The 96 MiB send, pulled out once it receives. The send takes its own
	# point first, so the point it receives is the newest on the disk, after
	# the one sent last; it runs in the background and writes its status to
	# a file when it ends.
	as_ali 'dd if=/dev/urandom of=/home/ali/backup-big.bin bs=1M count=96 2>/dev/null' ||
		failed "could not make the 96 MiB file as ali"
	rm -f "$send_rc"
	(/usr/bin/edel backup send >"$send_log" 2>&1; echo $? >"$send_rc") &
	i=0
	big=
	while [ "$i" -lt 60 ]; do
		big=$(ls "$mount_point/points" 2>/dev/null | tail -n 1)
		[ -n "$big" ] && [ "$big" != "$sent" ] && break
		big=
		sleep 1
		i=$((i + 1))
	done
	[ -n "$big" ] || failed "the 96 MiB send never started to receive"
	say "backup send started"

	usb=$(usb_device sda) || failed "the backup disk has no USB device to pull"
	echo 0 >"$usb/authorized" || failed "could not pull the backup disk out"
	say "backup disk pulled"
	i=0
	until [ -e "$send_rc" ] || [ "$i" -ge 60 ]; do
		sleep 1
		i=$((i + 1))
	done
	[ -e "$send_rc" ] || failed "the send did not stop 60 s after the disk was pulled"
	rc=$(cat "$send_rc")
	[ "$rc" != 0 ] || failed "the send finished although its disk was pulled out"
	say "backup send stopped with $rc"
	if grep -q 'taken out while sending' "$send_log"; then
		say "send said taken out"
	fi

	# Plugged back in: udev's trigger sends again by itself, a point of its
	# own newer than the pulled one. The disk is found by its UUID, then the
	# pin must name a point after the pulled one, and no send may still run.
	echo 1 >"$usb/authorized" || failed "could not plug the backup disk back in"
	plugged=$(date +%s)
	say "backup disk plugged back"
	i=0
	until [ -b "/dev/disk/by-uuid/$uuid" ] || [ "$i" -ge 60 ]; do
		sleep 1
		i=$((i + 1))
	done
	[ -b "/dev/disk/by-uuid/$uuid" ] || failed "the backup disk did not come back in 60 s"
	i=0
	newest=
	while [ "$i" -lt 120 ]; do
		newest=$(head -n 1 "$pins/$uuid" 2>/dev/null)
		[ -n "$newest" ] && [ "$(printf '%s\n%s\n' "$big" "$newest" | sort | tail -n 1)" = "$newest" ] && break
		newest=
		sleep 1
		i=$((i + 1))
	done
	if [ -z "$newest" ]; then
		# What the trigger and a send by hand say, for the failure's reason.
		say "backup why: log $( (logread 2>/dev/null || cat /var/log/messages 2>/dev/null) | grep edel-backup | tail -n 8 | tr '\n' ';')"
		say "backup why: maps $(ls /dev/mapper | tr '\n' ' ') mounts $(grep -c backup-disk /proc/mounts) pin $(tr '\n' ';' <"$pins/$uuid" 2>/dev/null)"
		say "backup why: by hand $(/usr/bin/edel backup send 2>&1 | tr '\n' ';')"
		failed "the pin did not name a point at or after $big 120 s after the disk came back"
	fi
	i=0
	while pgrep -f 'edel backup send' >/dev/null && [ "$i" -lt 60 ]; do
		sleep 1
		i=$((i + 1))
	done
	pgrep -f 'edel backup send' >/dev/null && failed "an edel backup send ran 60 s after the pin was written"
	say "backup disk back and sent in $(($(date +%s) - plugged)) s"

	# Read it with its key, read-only, and check the points and the marker.
	DM_DISABLE_UDEV=1 cryptsetup open --readonly --key-file "$key" "/dev/disk/by-uuid/$uuid" backup-check ||
		failed "the backup disk does not open read-only with its key"
	mkdir -p "$check_dir"
	mount -o ro /dev/mapper/backup-check "$check_dir" || failed "the backup disk does not mount read-only"
	points=0
	half=0
	for p in "$check_dir"/points/*; do
		[ -d "$p" ] || continue
		points=$((points + 1))
		if ! /usr/sbin/btrfs property get -t subvol "$p" ro 2>/dev/null | grep -q 'ro=true' ||
			/usr/sbin/btrfs subvolume show "$p" 2>/dev/null | grep -q 'Received UUID: -'; then
			half=$((half + 1))
		fi
	done
	marker="$check_dir/points/$newest/ali/marker-backup.txt"
	[ "$(cat "$marker" 2>/dev/null)" = backup-marker ] &&
		[ "$(stat -c %u "$marker" 2>/dev/null)" = "$(id -u ali)" ] ||
		failed "the newest point does not hold the marker as ali's"
	[ "$half" = 0 ] || failed "$half of the disk's points are half received or writable"
	umount "$check_dir"
	DM_DISABLE_UDEV=1 cryptsetup close backup-check
	say "backup disk $points points, half $half, marker OK, owner ali"
}

# damage_test: the damage check (M8.85, ADR-013) with the backup disk
# plugged in. Two files are damaged under the file system: one the backup
# disk holds, which comes back whole, and one it never got, whose owner alone
# is told its name, and which stops the backups until it is deleted.
damage_test() {
	first=/home/ali/backup-first.bin
	never=/home/ali/never-sent.bin
	was="$(md5sum <"$first") $(stat -c '%u %a %y' "$first")"
	as_ali "head -c 100000 /dev/urandom >$never" || failed "could not make $never as ali"
	sync
	/usr/libexec/edel-ci-damage "$first" || failed "could not damage $first"
	/usr/libexec/edel-ci-damage "$never" || failed "could not damage $never"
	began=$(date +%s)
	out=$(/usr/bin/edel backup check 2>&1)
	took=$(($(date +%s) - began))
	case $out in
	*never-sent* | *backup-first*) failed "the check said a file's name to everyone: $out" ;;
	*"2 damaged"*) ;;
	*) failed "the check did not find both files: $out" ;;
	esac
	# An hourly point at that moment holds the backup's lock: once more.
	[ "$(md5sum <"$first") $(stat -c '%u %a %y' "$first")" = "$was" ] || out="$out $(send_now 2>&1)"
	[ "$(md5sum <"$first") $(stat -c '%u %a %y' "$first")" = "$was" ] ||
		failed "the backup disk did not heal $first: $out"
	say "damage check found 2 and healed 1 in $took s"
	named=$(as_ali '/usr/bin/edel backup list' 2>/dev/null | grep 'is damaged')
	case $named in
	*backup-first*) failed "the healed file is still named: $named" ;;
	"$never is damaged"*) ;;
	*) failed "ali is not told of $never: $named" ;;
	esac
	say "damage status $(/usr/bin/edel status 2>/dev/null | sed -n 's/^files: //p')"
	out=$(/usr/bin/edel backup send 2>&1) && failed "a send took a damaged file: $out"
	case $out in
	*"as the disk under it is damaged"*) ;;
	*) failed "the send did not say that a file is damaged: $out" ;;
	esac
	as_ali "rm $never" || failed "could not delete $never as ali"
	out=$(send_now) || failed "the backup did not go on without the damaged file: $out"
	say "damage gone, backup sent"
}

# protected_test: the first start of the protected disk, with ali: the
# history and the factory reset (M8.82, ADR-013).
protected_test() {
	say "home mode $(stat -c %a /home/ali)"
	as_ali 'echo one >/home/ali/history-deleted && echo two >/home/ali/history-overwritten && echo gone >/home/ali/history-forgotten && /usr/sbin/btrfs subvolume create /home/ali/history-box' ||
		failed "could not make the markers and history-box as ali"
	P1=$(point) || failed "edel backup now took no point"
	as_ali 'rm /home/ali/history-deleted && echo changed >/home/ali/history-overwritten && rm /home/ali/history-forgotten' ||
		failed "could not delete and change the markers as ali"
	as_ali "/usr/bin/edel backup restore /home/ali/history-deleted --from $P1" ||
		failed "edel backup restore refused the deleted marker as ali"
	as_ali "/usr/bin/edel backup restore /home/ali/history-overwritten --from $P1" ||
		failed "edel backup restore refused the overwritten marker as ali"
	one=$(as_ali 'cat /home/ali/history-deleted')
	two=$(as_ali "cat '/home/ali/history-overwritten (restored $P1)'")
	changed=$(as_ali 'cat /home/ali/history-overwritten')
	say "history restored $one $two $changed"

	# Root's restore is refused, and says so with a nonzero status.
	/usr/bin/edel backup restore /home/ali/history-deleted --from "$P1" >/dev/null 2>&1
	say "history root refused $?"

	# Forget: the marker is deleted from the home first, then no point holds
	# it and every point is read-only again.
	as_ali 'rm -f /home/ali/history-forgotten' || failed "could not check the forgotten marker is gone"
	/usr/bin/edel backup forget /home/ali/history-forgotten || failed "edel backup forget refused the forgotten marker"
	held=0
	writable=0
	for p in $(ls "$history_dir" | grep -E '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{6}Z$'); do
		[ -e "$history_dir/$p/ali/history-forgotten" ] && held=$((held + 1))
		/usr/sbin/btrfs property get -t subvol "$history_dir/$p" ro | grep -q 'ro=false' && writable=$((writable + 1))
	done
	say "history forgotten $held writable $writable"

	# history-box is ali's own subvolume: the points leave it out, and the
	# list names it.
	say "history left out $(as_ali '/usr/bin/edel backup list' 2>/dev/null | grep -c 'is not in the history')"

	# Space: 500 MiB held by one point only, then the disk is filled outside
	# the homes until a write fails; edel backup now frees room, and the
	# next 8 MiB write succeeds.
	as_ali 'dd if=/dev/zero of=/home/ali/history-held bs=1M count=500 2>/dev/null' ||
		failed "could not make the 500 MiB file as ali"
	point >/dev/null || failed "no point took the 500 MiB file"
	as_ali 'rm /home/ali/history-held' || failed "could not delete the 500 MiB file"
	sync
	dd if=/dev/zero of=/data/ci-fill bs=1M 2>/dev/null
	full=$?
	dd if=/dev/zero of=/data/ci-probe bs=1M count=8 2>/dev/null
	probe=$?
	rm -f /data/ci-probe
	point >/dev/null
	made=$?
	dd if=/dev/zero of=/data/ci-after bs=1M count=8 2>/dev/null
	after=$?
	rm -f /data/ci-fill /data/ci-after
	sync
	if [ "$full" != 0 ] && [ "$probe" != 0 ] && [ "$made" = 0 ] && [ "$after" = 0 ]; then
		say "history space full then written"
	else
		failed "history space: fill $full, probe $probe, point $made, write $after"
	fi

	# M8.84c: a second person whose id is not the next free one, and a
	# setting, so the restore has ids and settings to bring back.
	adduser -D -u 1007 mia || failed "could not add mia"
	echo 'mia:edel-ci-mia' | chpasswd 2>/dev/null
	/usr/bin/edel settings set users.mia.admin=false region.timezone=Asia/Tashkent >/dev/null &&
		/usr/bin/edel settings apply >/dev/null || failed "could not set mia and the time zone"
	su -c 'echo mia-marker >/home/mia/marker-mia.txt' mia || failed "could not write as mia"

	backup_disk_test
	damage_test

	say "people before $(people)"
	# The reset erases the account, so the start after it finds no ali.
	say "factory reset asked"
	/usr/bin/edel factory-reset --yes || failed "edel factory-reset --yes refused"
}

# after_reset_report: the start after the factory reset (M8.82): the trash
# goes in a process of its own while the machine starts, and the home's
# subvolume is the only one left.
after_reset_report() {
	i=0
	while [ -e "$factory_reset_trash" ] && [ "$i" -lt 25 ]; do
		sleep 1
		i=$((i + 1))
	done
	say "after reset subvolumes $(/usr/sbin/btrfs subvolume list /data | awk '{print $NF}' | tr '\n' ' ')trash $([ -e "$factory_reset_trash" ] && echo kept || echo gone)"
	restore_test
}

# people: ali's and mia's ids, password (as a checksum), admin and seat, their
# homes' owner and mode, a file of each, and the time zone, on one line.
people() {
	for who in ali mia; do
		printf '%s %s ' "$(id -u "$who"):$(id -g "$who")" "$(sed -n "s/^$who:\([^:]*\):.*/\1/p" /etc/shadow | md5sum | cut -c1-8)"
		for group in admin seat; do
			id -Gn "$who" | tr ' ' '\n' | grep -qx "$group" && printf '%s ' "$group"
		done
		printf '%s ' "$(stat -c '%u:%g %a' "/home/$who")"
	done
	printf '%s %s %s\n' "$(cat /home/ali/marker-backup.txt)" "$(cat /home/mia/marker-mia.txt)" "$(cat /etc/timezone)"
}

# restore_try PASSPHRASE: edel backup restore-machine from the backup disk,
# again while the start's own point holds the lock (60 s at most). Prints
# what it said and gives its exit code.
restore_try() {
	n=0
	while :; do
		out=$(echo "$1" | /usr/bin/edel backup restore-machine /dev/sda 2>&1)
		rc=$?
		case "$out" in
		*"try again when it is done"*) [ "$n" -lt 60 ] || break ;;
		*) break ;;
		esac
		sleep 1
		n=$((n + 1))
	done
	echo "$out"
	return "$rc"
}

# nobody: whether no person has an account.
nobody() {
	! id ali >/dev/null 2>&1 && ! id mia >/dev/null 2>&1
}

# restore_test: a computer nobody has an account on, from the backup disk
# (M8.84c). A mount over /etc/passwd makes its replacement fail after the
# homes are swapped, as a cut there would; the second run then finishes.
restore_test() {
	i=0
	until [ -b /dev/sda1 ] || [ "$i" -ge 30 ]; do
		sleep 1
		i=$((i + 1))
	done
	out=$(restore_try not-the-one) && failed "restore-machine took a wrong passphrase: $out"
	nobody || failed "a refused restore made people"
	say "restore refused a wrong passphrase"
	mount --bind /etc/passwd /etc/passwd || failed "could not mount over /etc/passwd"
	out=$(restore_try edel-ci-backup) && failed "restore-machine did not say that /etc/passwd could not be written: $out"
	umount /etc/passwd
	nobody || failed "a cut restore made people: $out"
	[ -z "$(ls "$backup_keys")" ] || failed "a cut restore kept a key of the backup disk"
	say "restore cut before the accounts: $(echo "$out" | tail -n 1)"
	began=$(date +%s)
	out=$(restore_try edel-ci-backup) || failed "restore-machine refused: $out"
	say "restore took $(($(date +%s) - began)) s"
	out=$(restore_try edel-ci-backup) && failed "a second restore was not refused: $out"
	# The first send takes the disk over, from the point just restored.
	restored=$(head -n 1 "$data_dir"/history-pins/*)
	out=$(send_now) || failed "the restored computer could not send to its backup disk: $out"
	case $out in
	*"from $restored)"*) ;;
	*) failed "the restored computer did not send from $restored: $out" ;;
	esac
	say "restored computer sent $(echo "$out" | sed -n 's/.*(\([0-9][0-9]*\) MiB.*/\1/p') MiB from the point it was restored from"
	touch "$data_dir/ci-restored"
	sync
	say "restored, restarting"
	reboot
}

# on_disk COMMAND: runs COMMAND in the backup disk's folder, opened with this
# computer's key once no send holds it (30 s at most).
on_disk() {
	key=$(ls "$backup_keys"/*.key) || failed "the restored computer has no key for the backup disk"
	check_dir="$run_dir/backup-check"
	mkdir -p "$check_dir"
	i=0
	until DM_DISABLE_UDEV=1 cryptsetup open --key-file "$key" "/dev/disk/by-uuid/$(basename "$key" .key)" backup-check 2>/dev/null; do
		[ "$i" -lt 30 ] || failed "the backup disk does not open with the restored computer's key"
		sleep 1
		i=$((i + 1))
	done
	mount /dev/mapper/backup-check "$check_dir" || failed "the backup disk does not mount"
	(cd "$check_dir" && eval "$1")
	umount "$check_dir"
	DM_DISABLE_UDEV=1 cryptsetup close backup-check
}

# carry_on_test: after the restart the restored computer still sends only
# what changed; then the disk gets another owner, as when another computer
# was restored from it, and a send is refused and writes nothing.
carry_on_test() {
	out=$(send_now) || failed "the restored computer does not go on with its backup disk: $out"
	case $out in
	*"from "[0-9][0-9][0-9][0-9]-*) ;;
	*) failed "the restored computer sent everything again: $out" ;;
	esac
	owner=$(on_disk "sed -n 's/^owner = \"\(.*\)\"/\1/p' edel-backup.toml")
	[ "$owner" = "$(sha256sum <"$(ls "$backup_keys"/*.key)" | cut -d' ' -f1)" ] ||
		failed "the backup disk's owner is $owner, not the restored computer"
	on_disk "sed -i 's/^owner = .*/owner = \"another\"/' edel-backup.toml"
	before=$(on_disk 'ls points extras; cat edel-backup.toml')
	out=$(send_now) && failed "a disk of another computer was sent to: $out"
	case $out in
	*"backs up another computer now"*) ;;
	*) failed "a send to another computer's disk did not say so: $out" ;;
	esac
	[ "$(on_disk 'ls points extras; cat edel-backup.toml')" = "$before" ] ||
		failed "a refused send changed another computer's backup disk"
	say "restored computer goes on with its backup disk, another computer's is left alone"
}

# restored_report: the start after the restore.
restored_report() {
	say "people after $(people)"
	carry_on_test
	say "restored homes $(stat -c %i /data/home) left $([ -e "$homes_restore" ] || [ -e "$restored_settings" ] && echo some || echo none)"
	say "installed system up"
}

say "host key $(ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub | cut -d' ' -f2)"
if [ ! -b /dev/vdb ]; then
	# M8.81: vdc was installed with Protect your files, so its data is
	# btrfs and the homes are a subvolume (inode 256 on btrfs).
	kind=$(awk '$2 == "/data" { print $3 }' /proc/mounts)
	say "data $kind homes $(stat -c %i /data/home)"
	# M8.82: only the protected disk keeps a history; ab-test's ext4 disks
	# start as before.
	if [ "$kind" != btrfs ]; then
		say "installed system up"
	elif [ -e "$data_dir/ci-restored" ]; then
		restored_report
	elif id ali >/dev/null 2>&1; then
		protected_test
	else
		after_reset_report
	fi
	exit 0
fi
tries=0
until edel status | grep -q '^A: ok=1'; do
	tries=$((tries + 1))
	if [ "$tries" -ge 120 ]; then
		say "FAIL: slot A was never confirmed"
		exit 1
	fi
	sleep 1
done

# A refused install writes nothing; any install writes the partition
# tables at both ends first, so the first 64 MiB and the last 1 MiB show
# a write without reading the whole 10 GiB disk.
ends() {
	sectors=$(cat /sys/block/vdb/size)
	{
		dd if=/dev/vdb bs=1M count=64 2>/dev/null
		dd if=/dev/vdb bs=512 skip=$((sectors - 2048)) count=2048 2>/dev/null
	} | sha256sum | cut -d' ' -f1
}
# M6.6b: the settings file over https, from ci/https-serve.py on the
# runner; its throwaway authority comes over plain http first and is
# added to the machine's own, as a fleet adds its authority. The same
# file over plain http must be refused before anything is read.
tries=0
until wget -q -O /tmp/ca.pem http://10.0.2.2:8080/ca.pem; do
	tries=$((tries + 1))
	if [ "$tries" -ge 60 ]; then
		say "FAIL: the test authority never came over http"
		exit 1
	fi
	sleep 1
done
cat /tmp/ca.pem >>/etc/ssl/certs/ca-certificates.crt
say "authority trusted"
say "http refused: $(edel install /dev/vdb --settings http://10.0.2.2:8080/install.toml --plan 2>&1 </dev/null | tail -n 1 | sed 's/^edel install: //')"
file=https://10.0.2.2:8443/install.toml
before=$(ends)
edel install /dev/vdb --settings "$file" </dev/null
code=$?
after=$(ends)
if [ "$before" = "$after" ]; then
	say "exit code $code without --yes, disk unchanged"
else
	say "exit code $code without --yes, disk CHANGED"
fi
# The install walk (M8.15a) is timed here, in the guest, so the host's
# polling never counts; the guest's clock is the host's through QEMU's RTC.
began=$(date +%s)
if ! edel install /dev/vdb --settings "$file" --yes </dev/null; then
	say "FAIL: edel install --yes failed"
	exit 1
fi
say "walk install $(($(date +%s) - began)) 1"
sync

# M6.6b: with no arguments, edel install asks its questions on a
# terminal: the second serial port, made its controlling terminal, which
# ci/serial.py answers from the host. Then the new disk's data partition
# shows what the answers wrote.
if [ -b /dev/vdc ] && [ -c /dev/ttyS1 ]; then
	setsid -c edel install --encrypt --protect-files </dev/ttyS1 >/dev/ttyS1 2>&1
	say "tty exit $?"
	mkdir -p /run/tty-target
	# M8.2: vdc's data is encrypted with ali's password, and its header
	# names the console map of the keyboard answered.
	modprobe dm_crypt
	say "tty header $(cryptsetup luksDump /dev/vdc4 | sed -n 's/^Subsystem:[[:space:]]*//p')"
	if printf %s edel-ci-tty | DM_DISABLE_UDEV=1 cryptsetup open --key-file - /dev/vdc4 tty-data &&
		mount /dev/mapper/tty-data /run/tty-target; then
		say "tty settings $(tr '\n' ';' <"/run/tty-target${data_dir#/data}/$settings_name")"
		say "tty passwords $(stat -c %a "/run/tty-target${first_passwords#/data}") $(cut -c1-7 "/run/tty-target${first_passwords#/data}")"
		umount /run/tty-target
		DM_DISABLE_UDEV=1 cryptsetup close tty-data
	fi
fi
# M8.17b: the online install, from the list the host serves over plain
# http; slot A is read with debugfs and the data partition mounted, so
# the new disk is never started here.
if [ -b /dev/vdd ]; then
	edel install /dev/vdd --settings https://10.0.2.2:8443/online.toml \
		--online=http://10.0.2.2:8000/release.toml --allow-http --no-encrypt --yes </dev/null
	say "online exit $?"
	say "online slot $(debugfs -R 'cat /usr/lib/os-release' /dev/vdd2 2>/dev/null | sed -n 's/^VERSION_ID="\{0,1\}\([^"]*\)"\{0,1\}$/\1/p')"
	mkdir -p /run/online-target
	if mount -o ro /dev/vdd4 /run/online-target; then
		addon=$(cd "/run/online-target$addons_dir_on_data" && ls -d */pending/ci-hello.ext4 2>/dev/null)
		mark=$(cd "/run/online-target$addons_dir_on_data" && ls -d */pending/try 2>/dev/null)
		say "online add-on ${addon:-none} ${mark:+marked}"
		umount /run/online-target
	fi
fi
say "installed"
