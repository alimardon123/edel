#!/bin/sh
# splash-ab.sh ROUNDS CASE...: TEMPORARY, never to be merged (#769). Starts
# the desktop test image as the weak machine (2 processors, held to 2 of
# the runner's) ROUNDS times each without the start screen, with it, and
# with it at low priority, in turn, and prints when the desktop was ready.
set -u
rounds=$1
shift
mkdir -p out/splash-ab
i=0
while [ "$i" -lt "$rounds" ]; do
	i=$((i + 1))
	case $((i % 3)) in
	1) order='nosplash plainsplash nicesplash' ;;
	2) order='plainsplash nicesplash nosplash' ;;
	*) order='nicesplash nosplash plainsplash' ;;
	esac
	for arm in $order; do
		AB_WEAK='2 0,1' AB_SERIAL=$arm sh ci/desktop-test.sh "$@" >"out/splash-ab/$i-$arm.txt" 2>&1
		echo "== round $i, $arm, exit $?"
		tr -d '\r' <out/desktop-test.log | grep -aE 'start screen|DESKTOP-TEST: ready_seconds|Started in' | sed "s/^/AB $arm $i: /"
		pkill -f 'qemu-system-x86_64.*edel-desktop-grown' && sleep 2
	done
done
exit 0
