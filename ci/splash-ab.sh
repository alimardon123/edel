#!/bin/sh
# splash-ab.sh PAIRS CASE...: TEMPORARY, never to be merged (#769). Boots
# the desktop test image PAIRS times with the start screen and as often
# without it (the machine's serial number says nosplash), in turn, and
# times the game stand-in in each boot, so both see the same runner.
set -u
pairs=$1
shift
mkdir -p out/splash-ab
i=0
while [ "$i" -lt "$pairs" ]; do
	i=$((i + 1))
	order='on off'
	[ $((i % 2)) = 1 ] || order='off on'
	for arm in $order; do
		serial=splash
		[ "$arm" = on ] || serial=nosplash
		AB_SERIAL=$serial sh ci/desktop-test.sh "$@" smoothness >"out/splash-ab/$i-$arm.txt" 2>&1
		echo "== pair $i, start screen $arm, exit $?"
		grep -aE '^smoothness run|^FAIL' "out/splash-ab/$i-$arm.txt" | sed "s/^/AB $arm $i: /"
		tr -d '\r' <out/desktop-test.log | grep -aE 'start screen|DESKTOP-TEST: (ab_|ready_seconds)' | sed "s/^/AB $arm $i: /"
		pkill -f 'qemu-system-x86_64.*edel-desktop-grown' && sleep 2
	done
done
exit 0
