#!/bin/sh
# Roadmap M2.4: boots the install test image (ci/install-test/files) with a
# blank second disk. Its test service runs `edel install` without --yes
# (the plan, exit code 3, the disk unchanged) and then with --yes. The
# installed disk, out/install-target.img, is what ci/ab-test.sh boots next
# (M2.5); this script saves the live image's ssh host key for it.
# M6.6b: a third blank disk, out/install-tty.img, is installed by
# `edel install` with no arguments on the VM's second serial port, whose
# questions ci/serial.py answers from out/install-tty.sock; the
# transcript is out/install-tty.log, which must not show the password.
# M8.2: that install is --encrypt; vdc then starts alone and its data's
# passphrase is typed on its console, out/install-crypt.log. M8.81: it is
# --protect-files too, so its data must be btrfs with the homes a subvolume.
# M8.82: that start tests the homes' history as ali, then a factory reset
# restarts vdc in the same run (no -no-reboot on that run).
# M8.84: the same start also tests a backup disk, a 2 GiB USB disk the
# guest makes and sends the history to; the guest pulls that disk out
# mid-send through its own usb authorized file and plugs it back in.
# M8.85: with that disk back, the guest changes a byte of two files under the
# file system, and the damage check finds both and heals the one it can.
# M6.6b: the main install takes its settings file over https, from
# https-serve.py on the runner with a throwaway authority made for this
# run, which the guest fetches over plain http and adds to its own; the
# same file over plain http must be refused.
# M8.17b: a fourth blank disk, out/install-online.img, is installed with
# --online from the A/B test's signed update list (out/ab-test/update,
# served over plain http on the runner, --allow-http), so slot A is that
# newer release byte for byte and its add-on ci-hello, which the settings
# file names, waits on the new data partition to be tried at the first
# boot. Its slot is the image ab-test boots as its update, so this disk is
# not booted here.
set -eu
. ci/vm.sh
. ci/budgets.sh
. ci/names.sh

target=out/install-target.img
rm -f "$target"
# Two 4096 MiB slots, the ESP and room for data (M3.3b). Zeros written to
# it stay holes, so the copied slot costs the runner no disk.
truncate -s 10G "$target"
tty_disk=out/install-tty.img
tty_sock=out/install-tty.sock
rm -f "$tty_disk" "$tty_sock"
truncate -s 10G "$tty_disk"
# M8.84: the backup disk, a 2 GiB USB disk, written at 8 MiB/s so a 96 MiB
# send takes about 12 s and can be pulled out while it runs.
backup_disk=out/install-backup.img
rm -f "$backup_disk"
truncate -s 2G "$backup_disk"
# M8.17b: the online install's disk, and the release it downloads.
online_disk=out/install-online.img
rm -f "$online_disk"
truncate -s 10G "$online_disk"
online_list=out/ab-test/update
online_version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$online_list/release.toml" | head -n 1)
log=out/install-test.log
fail() {
	cat "$1"
	echo "FAIL: $2"
	exit 1
}

tls=out/install-tls
rm -rf "$tls"
mkdir -p "$tls/www"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=edel-ci-authority \
	-addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign,cRLSign \
	-keyout "$tls/ca.key" -out "$tls/www/ca.pem" 2>/dev/null
openssl req -newkey rsa:2048 -nodes -subj /CN=10.0.2.2 -keyout "$tls/server.key" -out "$tls/server.csr" 2>/dev/null
printf 'subjectAltName=IP:10.0.2.2\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\n' >"$tls/server.ext"
openssl x509 -req -in "$tls/server.csr" -CA "$tls/www/ca.pem" -CAkey "$tls/ca.key" -CAcreateserial \
	-days 1 -extfile "$tls/server.ext" -out "$tls/server.pem" 2>/dev/null
cp "ci/install-test/files$share_dir/ci/install.toml" "$tls/www/"
python3 ci/https-serve.py "$tls/www" "$tls/server.pem" "$tls/server.key" >out/install-https.log 2>&1 &
server=$!
printf 'format = 1\n\n[network]\nhostname = "ci-online"\n\n[addons]\ninstalled = ["ci-hello"]\n' >"$tls/www/online.toml"
python3 -m http.server 8000 --bind 127.0.0.1 --directory "$online_list" >out/install-online-http.log 2>&1 &
online_server=$!
trap 'kill "$server" "$online_server" 2>/dev/null || :' EXIT

# The answers, in the order edel install asks (edel::install::QUESTIONS);
# an empty answer takes the suggestion.
python3 ci/serial.py "$tty_sock" \
	'yes or no [no]: =yes' 'Language [en_US.UTF-8]: =de_DE.UTF-8' 'Keyboard [de]: =' \
	'back from a backup disk: =ali' 'Your password: =edel-ci-tty' 'The same password again: =edel-ci-tty' \
	'Time zone [Europe/Berlin]: =' 'Computer name [ali-vm]: =' 'Layout (=mac-like' 'Profile (=developer' 'such as sda: =vdc' 'Type vdc to erase it=vdc' \
	>out/install-tty.log 2>&1 &
typist=$!
run_vm "$log" 'INSTALL-TEST: (installed|FAIL)' "${INSTALL_TEST_TIMEOUT:-900}" -no-reboot \
	-drive if=none,id=disk0,format=raw,file=out/install-test/edel-vm-x86_64.img,snapshot=on \
	-device virtio-blk-pci,drive=disk0,bootindex=0 \
	-drive if=none,id=disk1,format=raw,file="$target",discard=unmap,detect-zeroes=unmap \
	-device virtio-blk-pci,drive=disk1 \
	-drive if=none,id=disk2,format=raw,file="$tty_disk",discard=unmap,detect-zeroes=unmap \
	-device virtio-blk-pci,drive=disk2 \
	-drive if=none,id=disk3,format=raw,file="$online_disk",discard=unmap,detect-zeroes=unmap \
	-device virtio-blk-pci,drive=disk3 \
	-chardev socket,id=tty1,path="$tty_sock",server=on,wait=off -serial chardev:tty1
kill "$typist" 2>/dev/null || :
grep -q 'INSTALL-TEST: installed' "$log" || fail "$log" "the live image did not install"
grep -q 'Install Edel OS on /dev/vdb' "$log" || fail "$log" "install showed no plan"
grep -q 'INSTALL-TEST: authority trusted' "$log" || fail "$log" "the guest could not fetch the test authority over http"
grep -q 'INSTALL-TEST: http refused: refused: http://10.0.2.2:8080/install.toml is plain http' "$log" ||
	fail "$log" "edel install did not refuse the settings file over plain http"
grep -q 'GET /install.toml' out/install-https.log || fail out/install-https.log "the installer never fetched the settings file over https"
# M1.12: slot A is copied as it was signed, checked against the stick's.
grep -q 'edel install: slot A is the running slot byte for byte' "$log" ||
	fail "$log" "install did not find slot A the running slot byte for byte"
grep -q 'INSTALL-TEST: exit code 3 without --yes, disk unchanged' "$log" ||
	fail "$log" "install without --yes did not exit 3 with the disk unchanged"
# M8.17b: the online install wrote the newer release, checked, and its
# add-on, which the stick does not have, fetched to be tried.
grep -q 'INSTALL-TEST: online exit 0' "$log" || fail "$log" "edel install --online did not install on vdd"
grep -q "Edel OS $online_version, .*, downloaded and checked" "$log" ||
	fail "$log" "the plan of the online install does not name release $online_version"
grep -q "edel install: slot A is release $online_version byte for byte, as its signed list gives it" "$log" ||
	fail "$log" "the online install did not check slot A against the signed list"
grep -q "INSTALL-TEST: online slot $online_version" "$log" ||
	fail "$log" "vdd's slot A is not release $online_version"
grep -q "INSTALL-TEST: online add-on $online_version/pending/ci-hello.ext4 marked" "$log" ||
	fail "$log" "the online install did not fetch ci-hello to be tried at the first boot"
grep -q 'GET /edel-vm-x86_64.ext4.gz' out/install-online-http.log ||
	fail out/install-online-http.log "the online install never downloaded the release's image"
# M6.6b: the answers typed on the serial port made the new disk's
# settings file, only the answers, and its password file, root's only.
tty_fail() {
	cat out/install-tty.log
	fail "$log" "$1"
}
value() {
	tr -d '\r' <"$log" | sed -n "s/.*INSTALL-TEST: $1 //p" | tail -n 1
}
[ "$(value 'tty exit')" = 0 ] || tty_fail "edel install with no arguments did not install on vdc (exit $(value 'tty exit'))"
answers=$(value 'tty settings')
for line in '[users.ali]' 'admin = true' 'hostname = "ali-vm"' 'language = "de_DE.UTF-8"' 'keyboard = "de"' 'preset = "mac-like"' 'profiles = ["developer"]'; do
	case $answers in
	*"$line"*) ;;
	*) tty_fail "the installed settings file lacks $line: $answers" ;;
	esac
done
case $answers in
*classic*) tty_fail "the installed settings file holds a default or a key not asked: $answers" ;;
esac
case $answers in
*'timezone = "Europe/Berlin"'*) ;;
*) tty_fail "the installed settings file lacks the time zone answered: $answers" ;;
esac
[ "$(value 'tty passwords')" = '600 ali:$6$' ] ||
	tty_fail "the password file is not ali's hash, root's only: $(value 'tty passwords')"
if grep -q edel-ci-tty out/install-tty.log; then
	tty_fail "the password was echoed on the terminal"
fi
[ "$(value 'tty header')" = keymap=de ] ||
	tty_fail "vdc's data is not encrypted with its header naming the de console map: $(value 'tty header')"

# M8.2: vdc alone starts and asks its data's passphrase on the serial
# console. The typist answers a wrong one, then the right one after 130 s,
# longer than the guard's 120 s: the wait is the person's, so the guard
# never restarts the machine meanwhile. M8.82: the start with ali tests the
# homes' history and asks a factory reset, which restarts the machine in
# this same QEMU run (no -no-reboot here, so the disk keeps its snapshot);
# the typist types the passphrase again for that start.
crypt_sock=out/install-crypt.sock
crypt_log=out/install-crypt.log
rm -f "$crypt_sock"
python3 ci/serial.py "$crypt_sock" 'Type its passphrase, the password it was installed with: =not-the-one' \
	"type it again.=@130 edel-ci-tty" \
	'INSTALL-TEST: factory reset asked=' \
	'Type its passphrase, the password it was installed with: =edel-ci-tty' \
	'INSTALL-TEST: restored, restarting=' \
	'Type its passphrase, the password it was installed with: =edel-ci-tty' \
	'INSTALL-TEST: installed system up=' \
	>"$crypt_log" 2>&1 &
typist=$!
vm_console=$crypt_sock main_log=$log main_waited=$waited
crypt_began=$(date +%s)
run_vm "$crypt_log" 'INSTALL-TEST: (installed system up|FAIL)' "${INSTALL_CRYPT_TIMEOUT:-900}" \
	-drive if=none,id=disk0,format=raw,file="$tty_disk",snapshot=on \
	-device virtio-blk-pci,drive=disk0,bootindex=0 \
	-device qemu-xhci,id=xhci \
	-drive if=none,id=bk,file="$backup_disk",format=raw,throttling.bps-write=8388608 \
	-device usb-storage,bus=xhci.0,drive=bk
vm_console='' log=$main_log crypt_waited=$waited waited=$main_waited
kill "$typist" 2>/dev/null || :
crypt_run=$(($(date +%s) - crypt_began))
echo "the protected disk's run took ${crypt_run} s"
if grep -q 'INSTALL-TEST: FAIL' "$crypt_log"; then
	fail "$crypt_log" "the protected disk's test stopped: $(grep 'INSTALL-TEST: FAIL' "$crypt_log" | tail -n 1)"
fi
[ "$found" = 1 ] || fail "$crypt_log" "the encrypted disk did not finish its test (no installed system up) after its passphrase was typed"
grep -q 'does not unlock this computer' "$crypt_log" || fail "$crypt_log" "a wrong passphrase was not refused"
grep -q 'edel-data: /data is encrypted, on /dev/mapper/edel-data' "$crypt_log" ||
	fail "$crypt_log" "/data is not on /dev/mapper/edel-data"
# M8.81: installed with Protect your files, so btrfs, homes a subvolume.
grep -q 'INSTALL-TEST: data btrfs homes 256' "$crypt_log" ||
	fail "$crypt_log" "vdc, installed with --protect-files, has no btrfs data partition with the homes as a subvolume"
# M8.82: the guest's lines in order, each naming what the history must show.
for line in 'home mode 700' \
	'history restored one two changed' \
	'history root refused [1-9]' \
	'history forgotten 0 writable 0' \
	'history left out 1' \
	'history space full then written' \
	'factory reset asked' \
	'after reset subvolumes home trash gone' \
	'installed system up'; do
	grep -q "INSTALL-TEST: $line" "$crypt_log" || fail "$crypt_log" "the protected disk did not print INSTALL-TEST: $line"
done
# M8.84: the backup disk's lines in order (fix 21: the guest pulls and plugs
# the disk itself), each a regular expression.
for line in 'backup disk listed /dev/sda' \
	'usb disk cap [0-9][0-9] MiB' \
	'backup disk made, sent everything' \
	'backup incremental [0-7] MiB from parent' \
	'backup send started' \
	'backup disk pulled' \
	'backup send stopped with [1-9]' \
	'send said taken out' \
	'backup disk plugged back' \
	'backup disk back and sent in [0-9][0-9]* s' \
	'backup disk [1-9][0-9]* points, half 0, marker OK, owner ali'; do
	grep -q "INSTALL-TEST: $line" "$crypt_log" || fail "$crypt_log" "the backup disk did not print INSTALL-TEST: $line"
done
# M8.85: two files damaged under the file system, one healed from the backup
# disk and one named to its owner; everyone's status names none.
for line in 'damage check found 2 and healed 1 in [0-9][0-9]* s' \
	'damage status checked .*, 1 damaged; edel backup list names yours' \
	'damage gone, backup sent'; do
	grep -q "INSTALL-TEST: $line" "$crypt_log" || fail "$crypt_log" "the damage check did not print INSTALL-TEST: $line"
done
damage_s=$(sed -n 's/.*INSTALL-TEST: damage check found 2 and healed 1 in \([0-9]*\) s.*/\1/p' "$crypt_log" | tail -n 1)
# M8.84c: everyone is back from the backup disk as they were before the reset.
for line in 'restore refused a wrong passphrase' \
	'restore cut before the accounts: .*could not write /etc/passwd' \
	'restore took [0-9][0-9]* s' \
	'restored computer sent [0-7] MiB from the point it was restored from' \
	"restored computer goes on with its backup disk, another computer's is left alone" \
	'restored homes 256 left none'; do
	grep -q "INSTALL-TEST: $line" "$crypt_log" || fail "$crypt_log" "the restore did not print INSTALL-TEST: $line"
done
people_before=$(tr -d '\r' <"$crypt_log" | sed -n 's/.*INSTALL-TEST: people before //p' | tail -n 1)
people_after=$(tr -d '\r' <"$crypt_log" | sed -n 's/.*INSTALL-TEST: people after //p' | tail -n 1)
case "$people_before" in
1000:1000\ *\ admin\ seat\ 1000:1000\ 700\ 1007:1007\ *\ seat\ 1007:1007\ 700\ backup-marker\ mia-marker\ Asia/Tashkent) ;;
*) fail "$crypt_log" "the people before the reset are not as the test made them: $people_before" ;;
esac
[ "$people_after" = "$people_before" ] ||
	fail "$crypt_log" "the restore brought back other people than before the reset: $people_after, not $people_before"
restore_s=$(sed -n 's/.*INSTALL-TEST: restore took \([0-9]*\) s.*/\1/p' "$crypt_log" | tail -n 1)
if grep -q edel-ci-backup "$crypt_log"; then
	fail "$crypt_log" "the backup disk's passphrase was echoed on the console"
fi
grep -q 'history of your files' out/install-tty.log ||
	fail out/install-tty.log "the plan of the install with --protect-files does not say so"
if grep -q 'edel guard: health not reached' "$crypt_log"; then
	fail "$crypt_log" "the guard counted the wait for the passphrase against the slot"
fi
if grep -q edel-ci-tty "$crypt_log"; then
	fail "$crypt_log" "the passphrase was echoed on the console"
fi
backup_inc=$(sed -n 's/.*INSTALL-TEST: backup incremental \([0-9]*\) MiB from parent.*/\1/p' "$crypt_log" | tail -n 1)
backup_back=$(sed -n 's/.*INSTALL-TEST: backup disk back and sent in \([0-9]*\) s.*/\1/p' "$crypt_log" | tail -n 1)
tr -d '\r' <"$log" 2>/dev/null | sed -n '/.*INSTALL-TEST: host key /{s///p;q;}' >out/install-live-key
[ -s out/install-live-key ] || fail "$log" "the live image printed no ssh host key"
# The install walk (M8.15a): the guest times `edel install --yes` itself.
set -- $(value 'walk install')
walk install "seconds=${1:-}" "steps=${2:-}" || fail "$log" "edel install is over its budget (walk install, docs/REVIEW-experience.md)"
cat "$log"
echo "PASS: install refused its settings file over plain http, took it over https from a server its own authority vouched for, showed its plan and exited 3 without --yes, then installed onto the blank disk, slot A byte for byte the stick's; with --online it installed release $online_version from a signed list instead, byte for byte, with its add-on fetched to be tried; with no arguments it asked its questions on a serial terminal, the password unechoed, and installed vdc with only the answers in its settings file and ali's password hash root's only, the profile picked among them, its data encrypted with that password, which vdc then asked at its start, refusing a wrong one and waiting 130 s for the right one without the guard restarting it; as ali through su, its history restored a deleted and an overwritten file beside the current ones, root's restore was refused, a forgotten file was in no point and every point read-only, its own subvolume was left out, and a full disk took a point that freed room for the next write; a 2 GiB USB backup disk, written at 8 MiB/s, took the first point whole, then the change alone (${backup_inc} MiB, from its parent), and a 96 MiB send that the guest pulled the disk out of mid-way was sent again by the plug-in trigger, the disk back and its newest point named ${backup_back} s later, every point received and read-only, the marker ali's; the damage check found the two files a byte was changed under, healed the one the backup disk had and named the other to ali alone, in ${damage_s} s; everyone came back from that disk after the reset below, and the restored computer went on backing up to it, from the point it was restored from, and left it alone once it named another computer; then a factory reset restarted the same run, and the start after found no ali and the trash gone (${waited}s, then ${crypt_waited}s, the protected run ${crypt_run}s)"
