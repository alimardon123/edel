#!/bin/sh
# sh ci/alpine-apps/hosts.sh OUT NEW LIST (M10.15, from build.sh, on the runner): do the apps built this
# month run on machines of another base? Each app of LIST (a file in OUT, apps.sh's APP lines) is run in
# German (run-apps.sh) from OUT/repo on the Alpine branch six before NEW and on Fedora, installed fresh,
# and on Debian from OUT/home, the home it was used in on Alpine NEW, copied whole: there it must find
# what it wrote and need nothing fetched again. The three run side by side. Writes the RESULT lines to
# OUT/hosts.txt, each with its machine, and prints a BAD line for each app and machine that failed, and a
# LOST line for a machine that ran none, which says nothing about the apps (its own mirrors, say).
# --self-test: checks the judging.
set -eu

# judge LIST LINES MACHINE...: the BAD and LOST lines
judge() {
	list=$1 lines=$2; shift 2
	for m in "$@"; do
		grep -q "^HOST machine=$m RESULT " "$lines" || { echo "LOST machine=$m"; continue; }
		sed -n 's/^APP .* id=\([^ ]*\) .*/\1/p' "$list" | while read -r id; do
			line=$(grep "^HOST machine=$m RESULT .* id=$id " "$lines" | head -1)
			f() { echo "$line" | sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
			why=
			[ "$(f drew)" = yes ] || why=draw
			if [ -z "$why" ] && [ "$m" = debian ]; then
				[ "$(f kept)" = yes ] || why=data
				[ -n "$why" ] || [ "$(f added_kib)" -lt 1024 ] || why=fetched
			fi
			[ -z "$why" ] || echo "BAD id=$id machine=$m why=$why"
		done
	done
}

if [ "${1:-}" = --self-test ]; then
	t=$(mktemp -d)
	for a in Good Undrawn Forgot Fetched Absent; do echo "APP layout=self branch=3.25 package=x id=org.a.$a command=x"; done >$t/list
	line() { echo "HOST machine=$1 RESULT layout=self id=org.a.$2 kept=$3 added_kib=$4 drew=$5 translated=yes"; }
	{
		for a in Good Undrawn Forgot Fetched Absent; do line fedora $a - 9999 yes; done
		line debian Good yes 0 yes; line debian Undrawn yes 0 no; line debian Forgot no 0 yes; line debian Fetched yes 5000 yes
	} >$t/lines
	got=$(judge $t/list $t/lines fedora debian older | paste -sd';' -)
	[ "$got" = "BAD id=org.a.Undrawn machine=debian why=draw;BAD id=org.a.Forgot machine=debian why=data;BAD id=org.a.Fetched machine=debian why=fetched;BAD id=org.a.Absent machine=debian why=draw;LOST machine=older" ] || { echo "FAIL: --self-test: hosts.sh judged: $got"; exit 1; }
	rm -rf $t; echo "PASS: hosts.sh made 5 checks"; exit 0
fi

out=$1 new=$2 list=$3
. ci/alpine-apps/box.sh
box "$new" "cp -a /out/home /out/home-debian"
run() { m=$1 image=$2 env=$3; box "$image" "$env sh /alpine-apps/run-apps.sh /out/repo /out/$list" >"$out/host-$m.log" 2>&1 || true; }
run older "${new%.*}.$((${new#*.} - 6))" "GPG_KEY=/out/repo.gpg" & a=$!
run fedora fedora:latest "GPG_KEY=/out/repo.gpg" & b=$!
run debian debian:trixie "GPG_KEY=/out/repo.gpg HOME_DIR=/out/home-debian KEEP=1" & c=$!
wait $a $b $c
for m in older fedora debian; do sed -n "s/^RESULT /HOST machine=$m RESULT /p" "$out/host-$m.log"; done >"$out/hosts.txt"
judge "$out/$list" "$out/hosts.txt" older fedora debian >"$out/hosts-judged.txt"
cat "$out/hosts-judged.txt"
for m in $(sed -n 's/^LOST machine=//p' "$out/hosts-judged.txt"); do echo "the end of $m's run:"; tail -5 "$out/host-$m.log"; done
box "$new" "rm -r /out/home /out/home-debian"
