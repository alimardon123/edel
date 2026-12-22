#!/bin/sh
# Roadmap M8.80 (ADR-013): ext4 against btrfs for the data partition, by
# measurement. Runs in an alpine container started with --privileged, on the
# runner's kernel: each filesystem gets a 4 GiB loop disk under LUKS2, as an
# encrypted install has it, and is timed three times (the median is kept)
# writing and reading 20,000 small files and one 1 GiB file, mounting, and
# filling to the last byte. btrfs also times a read-only snapshot and an
# incremental send. Last, one byte of an uncompressed 1 MiB file is flipped
# on the LUKS2 mapping while unmounted, and the file is read back: btrfs must
# refuse it with an I/O error, where ext4 gives the wrong bytes without a
# word. The real image's boot, memory and frame budgets are M8.81's checks.
# Usage: sh ci/data-fs.sh (on the host; it starts the container itself).
set -eu

OUT=${OUT:-out/data-fs}
RUNS=${DATA_FS_RUNS:-3}

if [ "${DATA_FS_INSIDE:-}" != yes ]; then
	# The base feature owns the Alpine branch and its image's digest (M5.27).
	ALPINE=${ALPINE:-alpine:$(sed -n 's/^branch = "v\(.*\)"$/\1/p' features/base.toml)@$(sed -n 's/^image_digest = "\(.*\)"$/\1/p' features/base.toml)}
	mkdir -p "$OUT"
	# A session behind a proxy passes its variables and CA bundle through.
	set -- --network host -e DATA_FS_INSIDE=yes -e DATA_FS_RUNS="$RUNS" -e OUT=/out
	for v in http_proxy https_proxy HTTP_PROXY HTTPS_PROXY no_proxy NO_PROXY; do
		eval "val=\${$v:-}"
		[ -n "$val" ] && set -- "$@" -e "$v=$val"
	done
	if [ -n "${DATA_FS_CA:-}" ]; then
		set -- "$@" -v "$DATA_FS_CA:/etc/ssl/certs/ca-certificates.crt:ro"
	fi
	exec docker run --rm --privileged "$@" -v "$PWD/ci/data-fs.sh:/data-fs.sh:ro" \
		-v "$PWD/$OUT:/out" "$ALPINE" sh /data-fs.sh
fi

apk add -q btrfs-progs cryptsetup e2fsprogs e2fsprogs-extra util-linux-misc losetup coreutils >/dev/null
work=/work
mkdir -p "$work"
results="$OUT/results.txt"
: >"$results"

say() { echo "$*" | tee -a "$results"; }

# Milliseconds since an arbitrary start, from the kernel's clock.
now() { awk '{ printf "%d\n", $1 * 1000 }' /proc/uptime; }

drop_caches() { sync; echo 3 >/proc/sys/vm/drop_caches; }

median() { sort -n | awk '{ a[NR] = $1 } END { print a[int((NR + 1) / 2)] }'; }

# The source trees, made once in the work directory: 20,000 files of 1 to
# 16 KiB in 200 folders, and 1 GiB of random bytes, so compression cannot
# flatter either filesystem.
make_sources() {
	mkdir -p "$work/small"
	i=0
	while [ "$i" -lt 200 ]; do
		mkdir -p "$work/small/d$i"
		i=$((i + 1))
	done
	head -c $((96 * 1024 * 1024)) /dev/urandom >"$work/pool"
	awk 'BEGIN {
		srand(80)
		for (n = 0; n < 20000; n++) {
			size = (1 + int(rand() * 16)) * 1024
			off = int(rand() * (96 * 1024 - 16)) * 1024
			printf "%d %d %d\n", n, size, off
		}
	}' | while read -r n size off; do
		tail -c +$((off + 1)) "$work/pool" | head -c "$size" >"$work/small/d$((n % 200))/f$n"
	done
	head -c $((1024 * 1024 * 1024)) /dev/urandom >"$work/large"
	head -c $((1024 * 1024)) /dev/urandom >"$work/probe"
}

# A fresh LUKS2 mapping named $1 on a new 4 GiB loop disk, its device in $dev.
open_disk() {
	rm -f "$work/$1.img"
	truncate -s 4G "$work/$1.img"
	loop=$(losetup -f --show "$work/$1.img")
	if [ "$luks" = no ]; then
		dev=$loop
		return
	fi
	printf 'edel-test' >"$work/key"
	cryptsetup luksFormat -q --type luks2 --pbkdf pbkdf2 --pbkdf-force-iterations 1000 \
		--key-file "$work/key" "$loop"
	cryptsetup open --key-file "$work/key" "$loop" "$1"
	dev=/dev/mapper/$1
}

close_disk() {
	umount "$work/mnt" 2>/dev/null || true
	[ "$luks" = no ] || cryptsetup close "$1"
	losetup -d "$loop"
	rm -f "$work/$1.img"
}

make_fs() {
	case $1 in
	ext4) mkfs.ext4 -q -F "$dev" ;;
	btrfs) mkfs.btrfs -q -f "$dev" ;;
	esac
}

# One run on filesystem $1: prints "name value" lines.
one_run() {
	fs=$1
	open_disk "data-$fs"
	t=$(now); make_fs "$fs"; echo "mkfs_ms $(($(now) - t))"
	mkdir -p "$work/mnt"
	t=$(now); mount "$dev" "$work/mnt"; echo "mount_ms $(($(now) - t))"
	echo "empty_avail_mib $(($(df -k "$work/mnt" | awk 'NR == 2 { print $4 }') / 1024))"
	[ "$fs" = btrfs ] && btrfs subvolume create "$work/mnt/home" >/dev/null || mkdir -p "$work/mnt/home"

	drop_caches
	t=$(now); cp -a "$work/small" "$work/mnt/home/"; sync; echo "small_write_ms $(($(now) - t))"
	drop_caches
	t=$(now); find "$work/mnt/home/small" -type f -exec cat {} + >/dev/null; echo "small_read_ms $(($(now) - t))"
	drop_caches
	t=$(now); dd if="$work/large" of="$work/mnt/home/large" bs=4M conv=fsync status=none; echo "large_write_ms $(($(now) - t))"
	drop_caches
	t=$(now); cat "$work/mnt/home/large" >/dev/null; echo "large_read_ms $(($(now) - t))"

	if [ "$fs" = btrfs ]; then
		mkdir -p "$work/mnt/snap"
		t=$(now); btrfs subvolume snapshot -r "$work/mnt/home" "$work/mnt/snap/1" >/dev/null; echo "snapshot_ms $(($(now) - t))"
		i=0
		while [ "$i" -lt 100 ]; do
			echo "changed $i" >>"$work/mnt/home/small/d$i/f$i"
			i=$((i + 1))
		done
		btrfs subvolume snapshot -r "$work/mnt/home" "$work/mnt/snap/2" >/dev/null
		t=$(now); bytes=$(btrfs send -q -p "$work/mnt/snap/1" "$work/mnt/snap/2" | wc -c); echo "send_ms $(($(now) - t))"
		echo "send_kib $((bytes / 1024))"
		t=$(now); btrfs subvolume delete "$work/mnt/snap/1" "$work/mnt/snap/2" >/dev/null; btrfs subvolume sync "$work/mnt" >/dev/null; echo "snapshot_delete_ms $(($(now) - t))"
	fi

	# Fill to the last byte, empty, and write again.
	rm -f "$work/mnt/home/large"
	t=$(now)
	dd if=/dev/zero of="$work/mnt/home/fill" bs=4M status=none 2>/dev/null || true
	sync
	echo "fill_ms $(($(now) - t))"
	full_used=$(df -k "$work/mnt" | awk 'NR == 2 { print $3 }')
	echo "full_used_mib $((full_used / 1024))"
	rm -f "$work/mnt/home/fill"
	sync
	[ "$fs" = btrfs ] && btrfs filesystem sync "$work/mnt" >/dev/null
	if echo after >"$work/mnt/home/after-full" && sync; then echo "write_after_full ok"; else echo "write_after_full failed"; fi
	close_disk "data-$fs"
}

# Flip one byte of an uncompressed 1 MiB file on filesystem $1; print what
# reading it back gives.
flip() {
	fs=$1
	open_disk "flip-$fs"
	make_fs "$fs"
	mount "$dev" "$work/mnt"
	cp "$work/probe" "$work/mnt/probe"
	sync
	# The file's first block on the mapping, in bytes.
	block=$(filefrag -v -b4096 "$work/mnt/probe" | awk '$1 == "0:" { sub(/\.\..*/, "", $4); print $4; exit }')
	umount "$work/mnt"
	at=$((block * 4096 + 4096 * 3 + 17))
	old=$(dd if="$dev" bs=1 skip="$at" count=1 status=none | od -An -tu1 | tr -d ' ')
	printf "\\$(printf '%03o' $(((old + 1) % 256)))" | dd of="$dev" bs=1 seek="$at" conv=notrunc status=none
	sync
	echo 3 >/proc/sys/vm/drop_caches
	mount "$dev" "$work/mnt"
	if cat "$work/mnt/probe" >"$work/read-back" 2>"$work/read-err"; then
		if cmp -s "$work/probe" "$work/read-back"; then
			result="read the right bytes (the flip missed the file)"
		else
			result="read wrong bytes without an error"
		fi
	else
		result="refused: $(tr '\n' ' ' <"$work/read-err" | sed 's/^.*: //')"
	fi
	echo "flip_$fs $result"
	if [ "$fs" = btrfs ]; then
		scrub=$(btrfs scrub start -B "$work/mnt" 2>&1 | awk '/csum=|error details|csum/ { print; exit }')
		echo "flip_btrfs_scrub ${scrub:-no report}"
	fi
	umount "$work/mnt"
	[ "$luks" = no ] || cryptsetup close "flip-$fs"
	losetup -d "$loop"
	rm -f "$work/flip-$fs.img"
}

# A kernel without device-mapper (a cloud session's) runs without LUKS2 and
# says so; the runner has it.
luks=yes
[ -e /dev/mapper/control ] || modprobe dm_crypt 2>/dev/null || true
[ -e /dev/mapper/control ] || luks=no
say "M8.80: ext4 against btrfs for /data, LUKS2 $luks, kernel $(uname -r), median of $RUNS runs"
say "btrfs-progs $(apk info -e -v btrfs-progs | sed 's/^btrfs-progs-//'), e2fsprogs $(apk info -e -v e2fsprogs | sed 's/^e2fsprogs-//')"
make_sources
for fs in ext4 btrfs; do
	r=1
	while [ "$r" -le "$RUNS" ]; do
		one_run "$fs" >"$work/run-$fs-$r"
		r=$((r + 1))
	done
	for key in $(awk '{ print $1 }' "$work/run-$fs-1"); do
		vals=$(cat "$work"/run-"$fs"-* | awk -v k="$key" '$1 == k { $1 = ""; sub(/^ /, ""); print }')
		if echo "$vals" | grep -q '[^0-9]'; then
			say "$fs $key $(echo "$vals" | sort -u | tr '\n' ' ')"
		else
			say "$fs $key $(echo "$vals" | median)"
		fi
	done
done
for fs in ext4 btrfs; do
	flip "$fs" | tee -a "$results"
done
say "done"
