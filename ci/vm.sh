# Shared by the VM tests (sourced, not run): uses KVM when it can, finds the
# UEFI firmware, and runs QEMU until a line shows up on the serial console.

accel=tcg
[ -w /dev/kvm ] && accel=kvm

# OVMF is the UEFI firmware for QEMU; distributions keep it in different places.
ovmf_code=''
for f in /usr/share/OVMF/OVMF_CODE_4M.fd /usr/share/OVMF/OVMF_CODE.fd \
	/usr/share/ovmf/x64/OVMF_CODE.fd; do
	if [ -f "$f" ]; then
		ovmf_code=$f
		break
	fi
done
if [ -z "$ovmf_code" ]; then
	echo "no OVMF firmware found; install the ovmf package" >&2
	exit 1
fi
ovmf_vars=$(echo "$ovmf_code" | sed 's/CODE/VARS/')

# OVMF 2025.11 looks for a virtual machine host's parameters (IGVM) in the
# page at 0x812000: a memory map, whose first entry's page count is at +8,
# and a processor count at +0xc0. QEMU writes nothing there and a restart
# does not clear memory, but the page is the running system's to use, so
# whatever it left there is believed: a VM on 2026-12-21 took 973 for its
# processor count and waited for them for ever, silent before GRUB. QEMU
# therefore clears both numbers at every start and restart. The page is
# free that early in firmware without these parameters too.
ovmf_igvm=0x812000

# run_vm LOG PATTERN TIMEOUT [QEMU ARGUMENTS...]
# Boots a VM with its serial console written to LOG until PATTERN (an
# extended regex) appears, QEMU exits, or TIMEOUT seconds pass. Sets found
# to 1 if PATTERN appeared, and waited to the seconds it took. vm_net adds
# options to the user network, such as ",hostfwd=tcp:127.0.0.1:2222-:22";
# with keep_vm=1 a VM that showed PATTERN keeps running until stop_vm.
# With vm_stamp=1 each finished line of LOG starts with the seconds since
# QEMU started, taken on the host as the line arrives, so the services of
# a boot can be timed without changing the image (the budgets use it).
# With vm_console=SOCKET the serial console is a unix socket QEMU serves
# and waits on before starting (M6.6b), so a typist (ci/serial.py) can
# answer the console; the caller starts it with its output going to LOG,
# which run_vm then leaves in place. With vm_serial=none the machine has no
# serial port at all, as most laptops, and LOG stays empty.
run_vm() {
	log=$1 pattern=$2 timeout_s=$3
	shift 3
	vars=$(mktemp)
	monitor=$(mktemp -u)
	cp "$ovmf_vars" "$vars"
	[ -n "${vm_console:-}" ] || rm -f "$log"
	serial=$log stamper=''
	if [ "${vm_stamp:-0}" = 1 ]; then
		serial=$(mktemp -u)
		mkfifo "$serial"
		python3 -u -c 'import sys, time
start = time.monotonic()
for line in sys.stdin.buffer:
    sys.stdout.buffer.write(b"%8.3f " % (time.monotonic() - start) + line)
    sys.stdout.buffer.flush()' <"$serial" >"$log" &
		stamper=$!
	fi
	console="file:$serial"
	[ "${vm_serial:-}" != none ] || console=none
	if [ -n "${vm_console:-}" ]; then
		console=chardev:console
		set -- -chardev socket,id=console,path="$vm_console",server=on,wait=on "$@"
	fi
	echo "booting with $accel, waiting up to ${timeout_s}s for: $pattern"
	# vm_cpus, when set, holds QEMU to those host processors (taskset's
	# list, such as 0,1), as the desktop test's weak machine is (M8.86).
	${vm_cpus:+taskset -c "$vm_cpus"} qemu-system-x86_64 \
		-machine q35,accel="$accel" -m 512 -smp 2 \
		-display none -monitor unix:"$monitor",server=on,wait=off -serial "$console" \
		-drive if=pflash,format=raw,readonly=on,file="$ovmf_code" \
		-drive if=pflash,format=raw,file="$vars" \
		-netdev user,id=net0"${vm_net:-}" -device virtio-net-pci,netdev=net0,romfile= \
		-device i6300esb -action watchdog=reset \
		-device loader,addr=$((ovmf_igvm + 0x8)),data=0,data-len=8 \
		-device loader,addr=$((ovmf_igvm + 0xc0)),data=0,data-len=8 \
		"$@" &
	qemu=$!
	found=0
	waited=0
	while [ "$waited" -lt "$timeout_s" ]; do
		if grep -qE "$pattern" "$log" 2>/dev/null; then
			found=1
			break
		fi
		kill -0 "$qemu" 2>/dev/null || break
		sleep 1
		waited=$((waited + 1))
	done
	# QEMU may have printed it and exited between two looks.
	if [ "$found" = 0 ] && grep -qE "$pattern" "$log" 2>/dev/null; then
		found=1
	fi
	[ "$found" = 1 ] || vm_state
	if [ "${keep_vm:-0}" = 1 ] && [ "$found" = 1 ]; then
		return 0
	fi
	stop_vm
}

# vm_state: says where a VM that is still running at its timeout stands: the
# state QEMU gives it and its processors' registers, twice a second apart,
# so a machine that hangs without a word on its console (in the firmware, or
# in the kernel's restart, as apps-test's on 2026-12-21) tells which.
vm_state() {
	kill -0 "$qemu" 2>/dev/null || return 0
	echo "the VM still ran at its timeout; QEMU says:"
	python3 -I -c '
import socket, sys, time
s = socket.socket(socket.AF_UNIX)
s.settimeout(2)
s.connect(sys.argv[1])
for ask in ("info status", "info registers -a", "info registers -a"):
    s.sendall(ask.encode() + b"\n")
    time.sleep(1)
    text = s.recv(1 << 20).decode(errors="replace").replace("\r", "")
    keep = ("VM status", "CPU#", "RIP=", "EIP=", "CS =", "CR0=")
    print("\n".join(l for l in text.split("\n") if l.startswith(keep)))
' "$monitor" || echo "QEMU's monitor did not answer"
}

# stop_vm: stops the VM run_vm started.
stop_vm() {
	kill "$qemu" 2>/dev/null || true
	wait "$qemu" 2>/dev/null || true
	rm -f "$vars" "$monitor"
	if [ -n "$stamper" ]; then
		# QEMU closed the pipe, so the stamper reads its last line and
		# ends; one still waiting to open it (QEMU never started) is
		# stopped after 2 s.
		(sleep 2 && kill "$stamper" 2>/dev/null) &
		wait "$stamper" 2>/dev/null || true
		rm -f "$serial"
	fi
}

# flush_copy FILE: writes a disk image copy the runner just made out to
# its disk before a VM boots it, and says how long that took. Otherwise
# the copy's gigabytes are still waiting in the page cache, and the
# guest's first flush makes QEMU wait while all of them are written: a
# boot then measures the runner's disk (the stick's try walk read 6.2
# to 14.1 s on 2026-11-02, slowest on the runners slowest to copy).
flush_copy() {
	flush_began=$(date +%s%N)
	sync "$1"
	echo "  wrote the copy $1 out in $((($(date +%s%N) - flush_began) / 1000000)) ms before booting it"
}

# partition_out DISK N FILE: partition N of the disk image DISK, copied
# into the sparse file FILE (for debugfs); returns 1 when DISK has no
# partition N. Only the parts of DISK that hold data are copied (the
# file system's SEEK_DATA and SEEK_HOLE), by the kernel
# (copy_file_range), so a data partition of 6.6 GB that the guest has
# written little of copies in a fraction of the 4 s dd took reading
# its holes, which the live and install tests pay on every look.
partition_out() {
	part_place=$(sfdisk -d "$1" 2>/dev/null | sed -n "s/^[^ ]*[^0-9]$2 : start= *\([0-9]*\), size= *\([0-9]*\),.*/\1 \2/p")
	[ -n "$part_place" ] || return 1
	python3 -I -c '
import os, sys
src, dst = sys.argv[1], sys.argv[2]
start, size = int(sys.argv[3]) * 512, int(sys.argv[4]) * 512
end = start + size
fi = os.open(src, os.O_RDONLY)
fo = os.open(dst, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o644)
os.ftruncate(fo, size)
pos = start
while pos < end:
    try:
        data = os.lseek(fi, pos, os.SEEK_DATA)
    except OSError:
        break
    if data >= end:
        break
    hole = min(os.lseek(fi, data, os.SEEK_HOLE), end)
    at = data
    while at < hole:
        n = os.copy_file_range(fi, fo, hole - at, at, at - start)
        if n <= 0:
            sys.exit("partition_out: " + src + " ended early")
        at += n
    pos = hole
' "$1" "$3" "${part_place% *}" "${part_place#* }"
}

# partition_in FILE DISK N: FILE written back over partition N of DISK, in
# place and whole (no block skipped, as the partition's old bytes may not
# be zero where FILE's are); returns 1 when DISK has no partition N or FILE
# is larger than it.
partition_in() {
	part_place=$(sfdisk -d "$2" 2>/dev/null | sed -n "s/^[^ ]*[^0-9]$3 : start= *\([0-9]*\), size= *\([0-9]*\),.*/\1 \2/p")
	[ -n "$part_place" ] || return 1
	[ "$(stat -c %s "$1")" -le $((${part_place#* } * 512)) ] || { echo "partition_in: $1 does not fit partition $3 of $2"; return 1; }
	dd if="$1" of="$2" bs=4M oflag=seek_bytes seek=$((${part_place% *} * 512)) conv=notrunc status=none
}

# seal_slot FILE: the slot in FILE sealed again (M8.88), after a test
# changed its files on purpose, so it starts and fails only the way the
# test means; the slot's own tool owns the seal's format.
seal_slot() {
	sh features/ab-boot/usr/libexec/edel-verity seal "$1" >/dev/null
}

# slot_room FILE: room for a test's few files in the slot in FILE, a copy of
# the whole partition: a slot is shrunk to its files (M2.5), so one with
# under 256 free blocks grows, to 98 parts in 100 of the partition, as the
# seal and its hash tree (one block in 127) stand after the file system. A
# slot grown to the whole partition lost its seal and did not start.
slot_room() {
	room=$(dumpe2fs -h "$1" 2>/dev/null | sed -n 's/^Free blocks: *//p')
	[ "${room:-0}" -lt 256 ] || return 0
	resize2fs -f "$1" "$(($(stat -c %s "$1") / 4096 * 98 / 100))" >/dev/null 2>&1
}

# main_image FILE: the gzipped desktop image (edel-x86_64.img.gz) of the
# newest push to main, which CI keeps 14 days as the artifact
# edel-try-x86_64 (docs/TRY-IT.md), into FILE; false when GH_TOKEN is
# unset or none is kept. On a push to main the run's own build has kept
# its artifact before the lanes start, so this run's (GITHUB_RUN_ID) is
# passed over: it is no older than the build it would be updated to. The upgrade test (M3.5) updates it until a
# preview exists, and the measurements take it (measured_image).
main_image() {
	[ -n "${GH_TOKEN:-}" ] || return 1
	main_api="https://api.github.com/repos/${GITHUB_REPOSITORY:-alimardon123/edel}/actions/artifacts"
	main_id=$(curl -fsS -H "Authorization: Bearer $GH_TOKEN" "$main_api?name=edel-try-x86_64&per_page=20" | python3 -c '
import json, sys
kept = [a for a in json.load(sys.stdin)["artifacts"]
        if not a["expired"] and a["workflow_run"]["head_branch"] == "main"
        and str(a["workflow_run"]["id"]) != sys.argv[1]]
kept.sort(key=lambda a: a["created_at"], reverse=True)
print(kept[0]["id"] if kept else "")' "${GITHUB_RUN_ID:-}") || return 1
	[ -n "$main_id" ] || return 1
	curl -fsSL -H "Authorization: Bearer $GH_TOKEN" -o "$1.zip" "$main_api/$main_id/zip" || return 1
	python3 -c 'import sys, zipfile, shutil
with zipfile.ZipFile(sys.argv[1]) as z, z.open("edel-x86_64.img.gz") as src, open(sys.argv[2], "wb") as out:
    shutil.copyfileobj(src, out, 4 << 20)' "$1.zip" "$1"
	main_ok=$?
	rm -f "$1.zip"
	return "$main_ok"
}

# measured_image FILE: the gzipped disk image a measurement of Edel OS
# (desktop-memory.sh, lightness.sh) boots, into FILE: the published release
# RELEASE_TAG's own, so its page carries its own numbers (M8.78), or with
# no RELEASE_TAG main's newest.
measured_image() {
	if [ -n "${RELEASE_TAG:-}" ]; then
		curl -fsSL --retry 3 -o "$1" "https://github.com/${GITHUB_REPOSITORY:-alimardon123/edel}/releases/download/$RELEASE_TAG/edel-x86_64.img.gz"
	else
		main_image "$1"
	fi
}
