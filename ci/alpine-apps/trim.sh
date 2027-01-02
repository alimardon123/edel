#!/bin/sh
# trim.sh ROOT (M10.37), from apps.sh, in an alpine container: takes out of ROOT, an app's packages as
# apk installed them, what unused.list names, and then every library that only what went linked to, so
# the app is a smaller download and its disk use falls. A named package that something left still links
# to stays. Fails when a program or library left would miss one it links to. Prints TRIMMED mib=N
# files=N kept=PACKAGES. trim.sh --self-test: trims a planted root, with planted links.
set -eu

# plan LIST: from "file PACKAGE PATH" and "elf PATH SONAME NEEDED,NEEDED" lines on standard input, the paths to take
# out, one a line, then "kept PACKAGE" for each named package that stays
plan() {
	awk -v list="$1" '
	BEGIN {
		while ((getline line <list) > 0) {
			split(line, w, " ")
			if (w[1] == "package") named[w[2]] = 1
			else if (w[1] == "path") { sub(/^path /, "", line); paths[++np] = line }
		}
	}
	$1 == "file" { pkg[$3] = $2; files[++nf] = $3 }
	$1 == "elf" { so[$2] = $3; need[$2] = $4; elves[++ne] = $2; if ($3 != "-") from[$3] = $2 }
	function goes(f, i) {
		if (f in gone) return 1
		if (pkg[f] in named) return 1
		for (i = 1; i <= np; i++) if (f ~ paths[i]) return 1
		return 0
	}
	END {
		# a named package stays while something left links to it
		do {
			again = 0
			for (i = 1; i <= ne; i++) if (!goes(elves[i])) {
				n = split(need[elves[i]], w, ",")
				for (j = 1; j <= n; j++) if (w[j] in from && (p = pkg[from[w[j]]]) in named && p != pkg[elves[i]]) { delete named[p]; print "kept " p; again = 1 }
			}
		} while (again)
		for (i = 1; i <= nf; i++) if (goes(files[i])) gone[files[i]] = 1
		# a library whose every user went goes too; one nothing linked to is opened by name, and stays
		do {
			again = 0
			split("", used); split("", had)
			for (i = 1; i <= ne; i++) {
				n = split(need[elves[i]], w, ",")
				for (j = 1; j <= n; j++) if (from[w[j]] != elves[i]) { had[w[j]] = 1; if (!(elves[i] in gone)) used[w[j]] = 1 }
			}
			for (i = 1; i <= ne; i++) { e = elves[i]; if (!(e in gone) && so[e] != "-" && from[so[e]] == e && (so[e] in had) && !(so[e] in used)) { gone[e] = 1; again = 1 } }
		} while (again)
		for (f in gone) print f
	}'
}

# elves ROOT: an "elf" line for each program and library below ROOT
elves() { (cd "$1" && scanelf -R -y -B -F '%F|%S|%n#F' usr lib bin sbin 2>/dev/null | awk -F'|' '{ sub(/^\.\//, "", $1); print "elf", $1, ($2 == "" ? "-" : $2), ($3 == "" ? "-" : $3) }'); }

if [ "$1" = --self-test ]; then
	t=$(mktemp -d)
	printf 'package tools\npackage wanted\npath ^usr/lib/plugin-\n' >"$t/list"
	got=$(plan "$t/list" <<'F' | sort | paste -sd' ' -
file app usr/bin/app
file tools usr/bin/tool
file wanted usr/lib/libwanted.so.1
file big usr/lib/libbig.so.1
file deep usr/lib/libdeep.so.1
file both usr/lib/libboth.so.1
file named usr/lib/libopened.so.1
file plugins usr/lib/plugin-x.so
elf usr/bin/app - libwanted.so.1,libboth.so.1
elf usr/bin/tool - libboth.so.1
elf usr/lib/libwanted.so.1 libwanted.so.1 -
elf usr/lib/libbig.so.1 libbig.so.1 libdeep.so.1
elf usr/lib/libdeep.so.1 libdeep.so.1 -
elf usr/lib/libboth.so.1 libboth.so.1 -
elf usr/lib/libopened.so.1 libopened.so.1 -
elf usr/lib/plugin-x.so - libbig.so.1,libboth.so.1
F
)
	want="kept wanted usr/bin/tool usr/lib/libbig.so.1 usr/lib/libdeep.so.1 usr/lib/plugin-x.so"
	rm -rf "$t"
	[ "$got" = "$want" ] || { echo "FAIL: trim.sh --self-test: would take out '$got', not '$want'"; exit 1; }
	echo "PASS: trim.sh takes out what nothing left needs"; exit 0
fi

root=$1; here=$(dirname "$0")
apk add -q pax-utils >/dev/null
{
	# apk's own list: asking apk for each package took minutes
	awk '/^P:/ { p = substr($0, 3) } /^F:/ { d = substr($0, 3) } /^R:/ { print "file", p, d "/" substr($0, 3) }' "$(find "$root" -path '*/apk/db/installed')"
	elves "$root"
} >/tmp/trim.in
plan "$here/unused.list" </tmp/trim.in >/tmp/trim.out
kept=$(sed -n 's/^kept //p' /tmp/trim.out | sort -u | paste -sd, -)
before=$(du -sm "$root" | cut -f1)
grep -v '^kept ' /tmp/trim.out | while read -r f; do rm -f "$root/$f"; done
# the links that named a library that went, as libx.so.1 beside libx.so.1.2
find "$root/usr/lib" -type l ! -exec test -e {} \; -print | while read -r l; do
	case $(readlink "$l") in /*) ;; *) rm -f "$l" ;; esac
done
elves "$root" >/tmp/trim.left
# what a program left links to that was there before and is not now
missing=$(awk '{ f = $2; sub(/.*\//, "", f) } FNR == NR { left[$3] = left[f] = 1; next } $1 == "elf" && $3 != "-" && !($3 in left) { print $3 }' /tmp/trim.left /tmp/trim.in |
	awk 'FNR == NR { lost[$1] = 1; next } { n = split($4, w, ","); for (i = 1; i <= n; i++) if (w[i] in lost) print $2 " needs " w[i] }' - /tmp/trim.left | head -5)
[ -z "$missing" ] || { echo "FAIL: trim.sh took out a library that is still needed: $missing"; exit 1; }
echo "TRIMMED mib=$((before - $(du -sm "$root" | cut -f1))) files=$(grep -vc '^kept ' /tmp/trim.out) kept=${kept:--}"
