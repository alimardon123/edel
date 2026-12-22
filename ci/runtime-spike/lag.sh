#!/bin/sh
# lag.sh OLDEST APP... (the native Alpine apps tests, 2026-12-18), in an alpine container of the newest
# branch: would we ever have had to fix the Alpine apps' libraries ourselves? Their runtime and APP...
# are rebuilt from Alpine's newest stable branch every month and never patched by us, so the question
# is whether Alpine's newest branch carries every security fix Alpine made. From Alpine's security
# database (secdb), for every source package the set is made of: a fix in a newer branch (edge, for the
# newest) whose version is above the one a branch ships and that the branch does not list is a GAP.
# For the newest branch that is today's gap. For each older branch from OLDEST on, against the branch
# after it, it is an upper bound of the gap it had while it was the newest: secdb has no dates, so a
# fix made after the next branch came out counts too. Prints GAP and LAG lines.
set -eu
. /alpine-apps/common.sh
oldest=$1; shift
v=$(cut -d. -f1,2 /etc/alpine-release)
apk add -q jq curl >/dev/null
mk /tmp/set $RT "$@"
# the set's source packages, from apk's database (o: is a package's origin)
sed -n 's/^o://p' /tmp/set/lib/apk/db/installed | sort -u >/tmp/origins
echo "SET branch=$v packages=$(grep -c '^P:' /tmp/set/lib/apk/db/installed) origins=$(wc -l </tmp/origins)"
# fixes BRANCH: "origin version CVE" for every fix secdb lists in BRANCH (main and community)
fixes() {
	for r in main community; do curl -fsS https://secdb.alpinelinux.org/$1/$r.json; done |
		jq -r '.packages[].pkg | .name as $n | (.secfixes // {}) | to_entries[] | .key as $k | .value[] | "\($n) \($k) \(.)"' |
		awk 'NR == FNR { s[$1] = 1; next } $1 in s' /tmp/origins - | sort -u
}
# version BRANCH ORIGIN: the version BRANCH ships ORIGIN at, from its index
version() { apk --repositories-file /tmp/repos.$1 --allow-untrusted search -x -o "$2" 2>/dev/null | head -1 | sed "s/^.*-\([^-]*-r[0-9]*\)$/\1/"; }
m=${v%.*}.; n=${v#*.}
branches=""; i=${oldest#*.}; while [ $i -le $n ]; do branches="$branches v$m$i"; i=$((i + 1)); done
for b in $branches edge; do
	mirror=$(sed -n '1s|/v[0-9.]*/.*||p' /etc/apk/repositories)
	printf '%s/%s/main\n%s/%s/community\n' $mirror $b $mirror $b >/tmp/repos.$b
	apk -q --repositories-file /tmp/repos.$b --allow-untrusted update >/dev/null 2>&1 || true
	fixes $b >/tmp/fixes.$b
	[ -s /tmp/fixes.$b ] || { echo "FAIL: no security fixes read for $b"; exit 1; }
done
prev=""
for b in $branches edge; do
	if [ -n "$prev" ]; then
		gaps=0
		# a CVE the newer branch fixed, that the older one does not list, above the older one's version
		awk '{print $1, $3}' /tmp/fixes.$prev | sort -u >/tmp/listed
		while read -r o f cve; do
			grep -qx "$o $cve" /tmp/listed && continue
			have=$(version $prev $o); [ -n "$have" ] || continue
			[ "$(apk version -t "$have" "$f")" = "<" ] || continue
			echo "GAP branch=$prev origin=$o has=$have fixed_in=$b:$f $cve"; gaps=$((gaps + 1))
		done </tmp/fixes.$b
		kind=bound; [ $b = edge ] && kind=today
		echo "LAG branch=$prev against=$b kind=$kind gaps=$gaps fixes_listed=$(wc -l </tmp/fixes.$prev)"
	fi
	prev=$b
done
