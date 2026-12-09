# Shared by the CI scripts that check budgets (sourced, not run; M8.15a). It
# reads ci/budgets.toml for every script that checks a budget, and checks the
# walks a newcomer takes (docs/REVIEW-experience.md) against their
# walk_NAME_seconds and walk_NAME_steps budgets. Sourced functions share the
# caller's variables, so every variable a function sets starts with walk_ or
# budget_.

# budget KEY: the number KEY has in ci/budgets.toml.
budget() {
	awk -F= -v key="$1" '{ k = $1; gsub(/ /, "", k) } k == key { v = $2; sub(/#.*/, "", v); gsub(/ /, "", v); print v }' ci/budgets.toml
}

# walk_boot_seconds LOG: the seconds a boot in LOG took from the kernel
# running /init to the `Started in` line, Edel OS's own part of the start.
# The kernel's part before it is Alpine's, the same for every change, and
# it is what a slow runner stretches most (a fresh lane's kernel reached
# /init a quarter later than usual on 2026-10-24 and its walk failed), so
# a walk times only what a change can make slower. Prints nothing when
# either line is missing, which walk then fails.
walk_boot_seconds() {
	tr -d '\r' <"$1" | awk '
		init == "" && /\] Run \/init as init process/ { s = $0; sub(/\] Run \/init.*/, "", s); sub(/.*\[ */, "", s); init = s }
		started == "" && /Started in [0-9.]+ s/ { s = $0; sub(/.*Started in /, "", s); sub(/ s.*/, "", s); started = s }
		END { if (init != "" && started != "") printf "%.2f\n", started - init }'
}

# boot_gaps LOG N: the N longest waits between two lines of a boot in LOG
# from /init to `Started in`, with the line that ended each, for a log
# run_vm stamped (vm_stamp=1), so a slow walk shows where its seconds
# went. Prints nothing for a log without stamps.
boot_gaps() {
	tr -d '\r' <"$1" | awk '
		$1 !~ /^[0-9]+[.][0-9]+$/ { next }
		/\] Run \/init as init process/ { on = 1; last = $1; next }
		on { printf "%7.3f %s\n", $1 - last, $0; last = $1 }
		on && /Started in [0-9.]+ s/ { exit }' | sort -rn | head -n "$2" |
		sed 's/^/  waited /'
}

# boot_steps LOG: where the seconds of a boot in LOG went (M8.47), for a
# log run_vm stamped (vm_stamp=1): one line `END TOOK WHAT` for each part
# of the start (the firmware, GRUB loading Linux, Linux, the initramfs),
# then for each step OpenRC prints up to the confirmed slot, END being
# the seconds since QEMU started when it ended. A step's time runs from
# the end of the step before it, as OpenRC starts one at a time, so the
# lines a step prints are its own. Prints nothing for a log without
# stamps.
boot_steps() {
	tr -d '\r' <"$1" | sed 's/\x1b\[[0-9;?]*[A-Za-z]//g' | awk '
		$1 !~ /^[0-9]+[.][0-9]+$/ { next }
		{ t = $1; text = substr($0, index($0, $1) + length($1) + 1) }
		# part WHAT: one part of the start, ending at this line.
		function part(what) { printf "%.3f %.3f %s\n", t, t - last, what; last = t }
		slot == "" && /Edel OS: starting slot/ { slot = t; part("The firmware, to GRUB starting the slot"); next }
		slot != "" && kernel == "" && /\] Linux version / { kernel = t; part("GRUB loading Linux and the initramfs"); next }
		kernel != "" && init == "" && /\] Run \/init as init process/ { init = t; part("Linux, to the initramfs"); next }
		!on && /OpenRC .* is starting up/ { on = 1; part("The initramfs: drivers and the root, to OpenRC"); next }
		!on { next }
		/Started in [0-9.]+ s/ { started = 1 }
		!open && text ~ /^ \* .* \.\.\./ { name = text; sub(/^ \* /, "", name); sub(/ *\.\.\..*/, "", name); open = 1 }
		open && text ~ /\[ (ok|!!) \]/ {
			part(name)
			open = 0
			if (started) exit
		}'
}

# boot_address PCAP: the host clock's seconds (since 1970) when the
# machine first asked for an address over DHCP and when it got one, from
# the packets QEMU's filter-dump wrote (M8.47); prints nothing when no
# address was given.
boot_address() {
	python3 -I -c 'import struct, sys
asked = got = None
with open(sys.argv[1], "rb") as f:
    data = f.read()
at = 24
while at + 16 <= len(data):
    sec, usec, size, _ = struct.unpack_from("<IIII", data, at)
    frame = data[at + 16:at + 16 + size]
    at += 16 + size
    if len(frame) < 34 or frame[12:14] != b"\x08\x00" or frame[23] != 17:
        continue
    udp = 14 + (frame[14] & 15) * 4
    ports = struct.unpack_from("!HH", frame, udp)
    dhcp = udp + 8 + 240
    while dhcp + 2 <= len(frame) and frame[dhcp] not in (53, 255):
        dhcp += 1 if frame[dhcp] == 0 else 2 + frame[dhcp + 1]
    if dhcp + 2 >= len(frame) or frame[dhcp] != 53:
        continue
    kind, when = frame[dhcp + 2], sec + usec / 1e6
    if ports == (68, 67) and asked is None:
        asked = when
    if ports == (67, 68) and kind == 5 and got is None:
        got = when
if asked is not None and got is not None:
    print("%.3f %.3f" % (asked, got))' "$1" 2>/dev/null || true
}

# host_load: the runner's processor time so far, all, waiting on disks
# (iowait) and taken by its own host (steal), in clock ticks, from
# /proc/stat; two readings give a span's share of each.
host_load() {
	awk '/^cpu / { print $2 + $3 + $4 + $5 + $6 + $7 + $8 + $9, $6, $9; exit }' /proc/stat
}

# Every key press, typed word or click a person makes on a walk goes through
# press, so the steps are counted where they are made.
walk_steps=0

# press ARGS...: one thing a person does on a walk (a key, a typed word, a
# click), counted as a step, then sent to the VM's console by ci/qmp.py.
press() {
	walk_steps=$((walk_steps + 1))
	python3 ci/qmp.py "$@"
}

# walk NAME MEASURE=VALUE...: checks one walk. MEASURE is seconds or steps;
# the measures are checked in the order given, and each is compared with
# walk_NAME_MEASURE (NAME's dashes become underscores). Returns 1 when a
# value is missing or not a number, has no budget, or is over its budget.
walk() {
	walk_name=$1
	shift
	walk_id=$(printf '%s' "$walk_name" | tr '-' '_')
	walk_said=''
	walk_over=0
	for walk_pair in "$@"; do
		walk_unit=${walk_pair%%=*}
		walk_value=${walk_pair#*=}
		case $walk_unit in
		seconds | steps) ;;
		*)
			echo "FAIL: walk $walk_name has no measure $walk_unit; use seconds or steps"
			return 1
			;;
		esac
		case $walk_value in
		'' | . | *[!0-9.]* | *.*.*)
			echo "FAIL: walk $walk_name measured $walk_unit $walk_value, not a time or count"
			return 1
			;;
		esac
		walk_limit=$(budget "walk_${walk_id}_${walk_unit}")
		if [ -z "$walk_limit" ]; then
			echo "FAIL: walk $walk_name has no budget walk_${walk_id}_${walk_unit} in ci/budgets.toml; add one from this measurement, $walk_value"
			return 1
		fi
		if ! awk -v m="$walk_value" -v b="$walk_limit" 'BEGIN { exit !(m <= b) }'; then
			walk_over=1
		fi
		walk_said="$walk_said${walk_said:+, }$walk_value $walk_unit (budget $walk_limit)"
	done
	if [ "$walk_over" = 1 ]; then
		walk_verdict='**over**'
	else
		walk_verdict=ok
	fi
	echo "walk $walk_name: $walk_said, $walk_verdict"
	if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		echo "Walk \`$walk_name\` (M8.15a): $walk_said, $walk_verdict." >>"$GITHUB_STEP_SUMMARY"
	fi
	[ "$walk_over" = 0 ]
}
