#!/bin/sh
# Desktop memory beside other systems (roadmap M8.36, the release
# readiness audit of 2026-10-25): the live desktop of one system, booted
# from its own download in the same QEMU machine as the others, at 4 GiB,
# which every one of them is made for, and at 1.5 GiB and 1 GiB, in the
# manner of Bryan Quigley's 2026 live-stick test. Run by the workflow
# "Desktop memory" when someone starts it or a release is published (M8.78),
# never on a schedule or a change.
#
#   sh ci/desktop-memory.sh SYSTEM   edel (the release RELEASE_TAG names, else
#                                    main's newest desktop image, read with
#                                    GH_TOKEN), ubuntu or fedora
#
# Every system gets the same machine: q35 with KVM, 2 processors, the
# standard VGA screen drawn in software, UEFI, a user network and a
# virtio balloon device, through which the guest's own kernel reports its
# memory; nothing is installed or changed inside any guest. Memory in use
# is MemTotal less MemAvailable, the number Edel OS's own memory budgets
# use. For each size the VM runs 300 s with nobody touching it (the
# desktop's idle number is the median of the last minute); then Firefox
# opens on a page that plays a video served from this host, the way a
# person opens it on each system (below), and the median of the last
# minute of 600 s more is the number with Firefox. Screenshots of each moment show whether
# the desktop, the browser and the video really came; a number without its
# picture is not a result, so its cell says "not shown" (shows, below).
# Edel OS's stick carries no Firefox (images/edel.toml's carry_apps), so its
# clock starts once edel-apps has installed the default apps. Results in out/desktop-memory/: SYSTEM-SIZE.png
# (idle), SYSTEM-SIZE-opened.png,
# SYSTEM-SIZE-firefox.png,
# SYSTEM-SIZE.samples, and SYSTEM.md, a table line each,
# under the head ci/release-numbers.sh gives it.
set -eu
. ci/vm.sh

system=${1:?say which system: edel, ubuntu or fedora}
dir=out/desktop-memory
ubuntu=https://releases.ubuntu.com/26.04
fedora=https://download.fedoraproject.org/pub/fedora/linux/releases/44/Workstation/x86_64/iso
mkdir -p "$dir/www"
rm -f "$dir/$system.md"

fail() {
	echo "FAIL: $*"
	exit 1
}

# fetch URL FILE SUM: URL into FILE, which must hash to SUM.
fetch() {
	curl -fsSL --retry 3 -o "$2" "$1" || fail "could not download $1"
	echo "$3  $2" | sha256sum -c --quiet - || fail "$1 does not match its published sha256"
}

# The system's start medium: QEMU arguments in media, its name in label.
case "$system" in
edel)
	measured_image "$dir/edel.img.gz" || fail "no image of ${RELEASE_TAG:-main (GH_TOKEN)} could be read"
	gunzip -c "$dir/edel.img.gz" | dd of="$dir/edel.img" bs=4M conv=sparse status=none
	rm "$dir/edel.img.gz"
	slot=$dir/slot.ext4
	partition_out "$dir/edel.img" 2 "$slot"
	label="Edel OS $(debugfs -R 'cat /usr/lib/os-release' "$slot" 2>/dev/null | sed -n 's/^VERSION_ID="\{0,1\}\([^"]*\)"\{0,1\}$/\1/p')"
	rm -f "$slot"
	# A stick with room for the default apps, which it installs itself.
	truncate -s +6G "$dir/edel.img"
	# As a USB stick, which starts the live session (M3.6); snapshot, so
	# every size starts it new.
	media="-drive if=none,id=stick,format=raw,file=$dir/edel.img,snapshot=on -device usb-storage,bus=xhci.0,drive=stick,removable=on,bootindex=0"
	;;
ubuntu)
	line=$(curl -fsS "$ubuntu/SHA256SUMS" | grep 'desktop-amd64\.iso$' | sort -V -k2 | tail -n 1)
	file=${line##*\*}
	fetch "$ubuntu/$file" "$dir/ubuntu.iso" "${line%% *}"
	label="Ubuntu ${file#ubuntu-}"
	label=${label%-desktop-amd64.iso}
	media="-drive if=none,id=cd,media=cdrom,readonly=on,file=$dir/ubuntu.iso -device ide-cd,drive=cd,bootindex=0"
	;;
fedora)
	sums=$(curl -fsSL "$fedora/" | grep -o 'Fedora-Workstation-[^"]*-CHECKSUM' | head -n 1)
	[ -n "$sums" ] || fail "no CHECKSUM file at $fedora"
	line=$(curl -fsSL "$fedora/$sums" | grep '^SHA256 (Fedora-Workstation-Live-.*\.iso)')
	file=$(echo "$line" | sed 's/^SHA256 (\(.*\)) = .*/\1/')
	fetch "$fedora/$file" "$dir/fedora.iso" "${line##* }"
	label="Fedora Workstation ${file#Fedora-Workstation-Live-}"
	label=${label%.x86_64.iso}
	media="-drive if=none,id=cd,media=cdrom,readonly=on,file=$dir/fedora.iso -device ide-cd,drive=cd,bootindex=0"
	;;
*) fail "there is no system $system; the systems are edel, ubuntu and fedora" ;;
esac

# The page Firefox opens: a video looping, made here so every system
# plays the same bytes.
if [ ! -f "$dir/www/video.webm" ]; then
	ffmpeg -loglevel error -f lavfi -i testsrc2=size=1280x720:rate=30 -t 20 \
		-c:v libvpx-vp9 -deadline realtime -b:v 1M "$dir/www/video.webm"
	printf '<!doctype html><title>video</title><video src="video.webm" autoplay muted loop style="width:100%%"></video>\n' >"$dir/www/index.html"
fi
python3 -m http.server 8000 --directory "$dir/www" >"$dir/http.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true; rm -f "$dir/edel.img" "$dir/ubuntu.iso" "$dir/fedora.iso"' EXIT

# median FILE FROM TO: the median in-use number of FILE's samples (lines
# of "SECONDS IN_USE TOTAL") from second FROM to TO, or "none".
median() {
	awk -v from="$2" -v to="$3" '$1 >= from && $1 <= to && $2 != "none" { print $2 }' "$1" | sort -n |
		awk '{ v[NR] = $1 } END { if (NR == 0) print "none"; else print v[int((NR + 1) / 2)] }'
}

# firefox_icon PNG: prints where Firefox's icon is on the screenshot PNG,
# as "X Y", or nothing: the 48 px square holding the most of both its
# orange flame and its purple globe, which no other icon in GNOME's
# dash or dock has together.
firefox_icon() {
	python3 - "$1" <<-'EOF'
		import sys
		sys.path.insert(0, "ci")
		import qmp
		width, height, rows = qmp.read_png(sys.argv[1])
		cells = {}
		for y in range(height):
		    for x in range(width):
		        r, g, b = rows[y][x]
		        orange = r > 220 and 90 < g < 200 and b < 90
		        purple = 70 < r < 190 and g < 90 and b > 170
		        if orange or purple:
		            c = cells.setdefault((x // 48, y // 48), [0, 0, 0, 0, 0])
		            c[0] += orange
		            c[1] += purple
		            c[2] += x
		            c[3] += y
		            c[4] += 1
		best = max(cells.values(), key=lambda c: min(c[0], c[1]), default=None)
		if best and min(best[0], best[1]) >= 50:
		    print(best[2] // best[4], best[3] // best[4])
	EOF
}

# shows desktop|video PNG: whether the screenshot PNG shows a desktop, or
# the video of the page above. Told on the pictures of the run of
# 2026-10-30: the desktops had 2282 colours or more, a black screen, a
# kernel's panic and a start screen 2 to 718; the video's bars, in full
# colours, filled 0.79 of the screen and nothing else more than 0.02.
shows() {
	[ -s "$2" ] && python3 - "$1" "$2" <<-'EOF'
		import sys
		sys.path.insert(0, "ci")
		import qmp
		what, path = sys.argv[1:]
		width, height, rows = qmp.read_png(path)
		if what == "desktop":
		    shown = len({pixel for row in rows for pixel in row}) >= 1000
		else:
		    full = sum(max(p) > 200 and min(p) < 50 for row in rows for p in row)
		    shown = full >= width * height * 0.3
		sys.exit(0 if shown else 1)
	EOF
}

# default_apps: waits until edel-apps has installed Edel OS's default
# apps, Firefox among them, on this start, with Shift each minute so the
# session does not lock.
default_apps() {
	waited=0
	until tr -d '\r' <"$run.serial" 2>/dev/null | grep -qa 'edel-apps: installed the default apps'; do
		waited=$((waited + 10))
		[ "$waited" -le 1200 ] || {
			tail -n 40 "$run.serial"
			kill "$qemu" 2>/dev/null || true
			fail "edel-apps did not install the default apps within 1200 s"
		}
		sleep 10
		[ $((waited % 60)) -ne 0 ] || python3 ci/qmp.py key shift || true
	done
	python3 ci/qmp.py key shift || true
	echo "$system $size: the default apps were in $waited s after the start"
}

# measure MIB: one run at MIB of memory.
measure() {
	size=$1 run=$dir/$system-$1
	export QMP="$dir/qmp.sock"
	rm -f "$QMP" "$run.samples"
	cp "$ovmf_vars" "$dir/vars.fd"
	# shellcheck disable=SC2086 # media holds several arguments
	qemu-system-x86_64 -machine q35,accel="$accel" -m "$size" -smp 2 \
		-display none -vga std \
		-drive if=pflash,format=raw,readonly=on,file="$ovmf_code" \
		-drive if=pflash,format=raw,file="$dir/vars.fd" \
		-netdev user,id=net0 -device virtio-net-pci,netdev=net0,romfile= \
		-device virtio-balloon-pci,id=balloon0 -device qemu-xhci,id=xhci -device usb-tablet,bus=xhci.0 \
		-qmp unix:"$QMP",server=on,wait=off -serial file:"$run.serial" \
		$media &
	qemu=$!
	[ "$system" != edel ] || default_apps
	start=$(date +%s)
	# sample UNTIL: a sample every 10 s until second UNTIL of the run.
	# Nothing touches a system before Firefox: Edel OS locks and GNOME
	# blanks an idle screen after 5 minutes, and keeping them awake with
	# a key or the pointer left Ubuntu's 1.5 GiB live session at a text
	# console in three runs of three, so the idle minute ends at 300 s.
	sample() {
		while [ $(($(date +%s) - start)) -lt "$1" ]; do
			sleep 10
			echo "$(($(date +%s) - start)) $(python3 ci/qmp.py memory 2>/dev/null || echo none)" >>"$run.samples"
		done
	}
	# The picture comes 20 s before that: Edel OS's screen goes dark at
	# 300 s, and a picture taken then shows no desktop.
	sample 280
	python3 ci/qmp.py screendump "$run.png" || true
	sample 300
	# Firefox, the way a person opens it. Edel OS: Super opens the
	# launcher, "firefox" and Return start it. GNOME's live sessions lost
	# those keys: Alt+F2's run dialog and the overview's search kept
	# Firefox after Return in every Fedora run, and once the overview
	# took no letters at all, so a click on Firefox's icon opens it there,
	# found on the screen as its place moves with the apps running: in
	# Ubuntu's dock, or the dash of Fedora's overview, which Super shows
	# when the live session has not.
	case "$system" in
	edel)
		python3 ci/qmp.py key meta_l || true
		sleep 3
		python3 ci/qmp.py type firefox || true
		sleep 5
		python3 ci/qmp.py key ret || true
		;;
	*)
		at=$(firefox_icon "$run.png" || true)
		if [ -z "$at" ]; then
			python3 ci/qmp.py key meta_l || true
			sleep 3
			python3 ci/qmp.py screendump "$run-overview.png" || true
			at=$(firefox_icon "$run-overview.png" || true)
		fi
		echo "$system $size: Firefox's icon at ${at:-nowhere}"
		# shellcheck disable=SC2086 # at holds X and Y
		[ -z "$at" ] || python3 ci/qmp.py click $at || true
		;;
	esac
	sample 420
	python3 ci/qmp.py screendump "$run-opened.png" || true
	case "$system" in
	edel)
		python3 ci/qmp.py key tab || true
		sleep 1
		python3 ci/qmp.py key ret || true
		sleep 5
		;;
	esac
	# The page, typed into the address bar twice: GNOME's Firefox was
	# not yet on the screen at 420 s in every run that clicked its icon,
	# while memory showed it starting, so each system gets the same 600 s
	# from the click, and the minute after it is the number.
	python3 ci/qmp.py key ctrl-l || true
	sleep 2
	python3 ci/qmp.py type 'http://10.0.2.2:8000/\n' || true
	sample 660
	python3 ci/qmp.py key ctrl-l || true
	sleep 2
	python3 ci/qmp.py type 'http://10.0.2.2:8000/\n' || true
	sample 900
	python3 ci/qmp.py screendump "$run-firefox.png" || true
	state=$(python3 ci/qmp.py status 2>/dev/null || echo stopped)
	kill "$qemu" 2>/dev/null || true
	wait "$qemu" 2>/dev/null || true
	idle=$(median "$run.samples" 240 305)
	firefox=$(median "$run.samples" 840 905)
	peak=$(awk '$2 != "none" { print $2 }' "$run.samples" | sort -n | tail -n 1)
	echo "$system $size: read $idle idle, $firefox with Firefox, ${peak:-none} at most; the VM was $state at the end"
	shows desktop "$run.png" || idle='not shown'
	shows video "$run-firefox.png" || firefox='not shown' peak='not shown'
	echo "| $label | $size | $idle | $firefox | ${peak:-none} |" | tee -a "$dir/$system.md"
}

measure 4096
measure 1536
measure 1024
