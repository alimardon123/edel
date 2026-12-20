#!/bin/sh
# Test only (roadmap M2.4), run by the edel-install-test service. On the
# live image, with a blank second disk /dev/vdb: once the running slot is
# confirmed, `edel install` without --yes must show its plan, exit 3 and
# leave the disk as it was; with --yes it installs. The installed system
# runs this too, from its copy of the slot, and only reports its ssh host
# key, which must differ from the live image's. With a third disk /dev/vdc
# and a second serial port, `edel install` with no arguments installs on it
# from the answers typed there (M6.6b), its data encrypted (M8.2) and
# on btrfs (Protect your files, M8.81).
# M8.82: on that protected disk, the first start (with ali) tests the
# homes' history as ali through su, then asks a factory reset, which
# restarts the machine; the start after finds no ali, waits for the trash
# to go and reports that.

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
say "installed"
