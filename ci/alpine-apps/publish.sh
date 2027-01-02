#!/bin/sh
# sh ci/alpine-apps/publish.sh OUT URL [--self-test] (M10.12, the workflow "Publish Alpine's own
# apps", after build.sh): readies OUT/repo, the signed repository build.sh made, to be served at URL.
# Puts the remote file machines have (the apps feature's edel-apps.flatpakrepo, with the address and
# the key) into it, for any other Linux (`flatpak remote-add edel URL/edel-apps.flatpakrepo`), and
# fails when the repository has grown past what GitHub Pages serves (1 GB a site, read on 2026-12-22), with room to spare,
# so the move to another store (Cloudflare R2, Alimardon's word of 2026-12-22) comes before it is
# needed. With EDEL_APPS_RELEASE, the address of this month's release downloads, it also
# writes OUT/repo/archive.toml, the one index of every version in the history archive: what URL
# serves now, less the versions whose file is gone, with archive.sh's VERSION lines of OUT/results.txt added. `edel app`,
# Settings and a website read it (planned). Prints PUBLISH size_mib=N limit_mib=N.
set -eu
limit=${EDEL_APPS_LIMIT_MIB:-900}

# entries RELEASE: archive.toml's tables for archive.sh's VERSION lines on standard input, whose
# files are at RELEASE/FILE
entries() {
	sed -n 's/^VERSION id=\([^ ]*\) version=\([^ ]*\) built=\([^ ]*\) file=\([^ ]*\)$/\1 \2 \3 \4/p' | while read -r id ver day file; do
		printf '\n[[app]]\nid = "%s"\nversion = "%s"\nbuilt = "%s"\nrepository = "%s/%s"\n' $id $ver $day "$1" $file
	done
}

# kept INDEX: INDEX without the versions whose file is not where it says, which gone FILE tells
gone() { [ "$(curl -sSIL -o /dev/null -w '%{http_code}' "$1")" = 404 ]; }
kept() {
	for f in $(sed -n 's/^repository = "\(.*\)"$/\1/p' "$1" | sort -u); do ! gone "$f" || echo "$f"; done >"$1.gone"
	awk -v gone="$1.gone" 'BEGIN { while ((getline f <gone) > 0) bad["repository = \"" f "\""] = 1; RS = ""; ORS = "\n\n"; FS = "\n" } { for (i = 1; i <= NF; i++) if ($i in bad) next; print }' "$1" | sed '$d'
	rm -f "$1.gone"
}

if [ "${3:-}" = --self-test ]; then
	t=$(mktemp -d); mkdir -p $t/repo; head -c 2097152 /dev/zero >$t/repo/big
	EDEL_APPS_LIMIT_MIB=1 sh "$0" $t https://example.invalid/ >/dev/null 2>&1 && { echo "FAIL: --self-test: a repository past the limit passed"; exit 1; }
	EDEL_APPS_LIMIT_MIB=10 sh "$0" $t https://example.invalid/ >/dev/null || { echo "FAIL: --self-test: a repository under the limit failed"; exit 1; }
	grep -q '^GPGKey=' $t/repo/edel-apps.flatpakrepo || { echo "FAIL: --self-test: no file written"; exit 1; }
	want=$(printf '\n[[app]]\nid = "org.a.B-qt"\nversion = "1.2-r0"\nbuilt = "2027-01-01"\nrepository = "https://r.invalid/2027-01/apps-2027-01-01.tar"\n')
	[ "$(echo 'VERSION id=org.a.B-qt version=1.2-r0 built=2027-01-01 file=apps-2027-01-01.tar' | entries https://r.invalid/2027-01)" = "$want" ] || { echo "FAIL: --self-test: the archive index entry"; exit 1; }
	{ echo "# the index"; printf 'VERSION id=org.a.A version=1 built=d file=there.tar\nVERSION id=org.a.A version=2 built=d file=lost.tar\nVERSION id=org.a.B version=3 built=d file=there.tar\n' | entries https://r.invalid; } >$t/idx
	gone() { [ "$1" = https://r.invalid/lost.tar ]; }
	[ "$(kept $t/idx | grep '^#\|^version' | paste -sd' ' -)" = '# the index version = "1" version = "3"' ] || { echo "FAIL: --self-test: the index without what is lost: $(kept $t/idx)"; exit 1; }
	rm -rf $t; echo "PASS: publish.sh made 5 checks"; exit 0
fi

out=$1 url=$2
top=$(dirname "$0")/../..
. "$top/ci/names.sh"
cp "$top/features/apps$own_apps_repo_file" "$out/repo/"
if [ -n "${EDEL_APPS_RELEASE:-}" ]; then
	idx=$out/repo/archive.toml
	# only a site that serves no index yet starts a new one: any other failure must not lose the old
	code=$(curl -sS -o "$idx" -w '%{http_code}' "${url%/}/archive.toml") || { echo "FAIL: could not read the archive's index at $url"; exit 1; }
	case $code in
	200) kept "$idx" >"$idx.new"; mv "$idx.new" "$idx" ;;
	404) echo "# Every version in the history archive of Alpine's own apps (ci/alpine-apps/archive.sh)" >"$idx" ;;
	*) echo "FAIL: the archive's index at $url answered $code"; exit 1 ;;
	esac
	entries "${EDEL_APPS_RELEASE%/}" <"$out/results.txt" >>"$idx"
	echo "INDEX versions=$(grep -c '^\[\[app\]\]' "$idx" || true)"
fi
size=$(du -sm "$out/repo" | cut -f1)
echo "PUBLISH size_mib=$size limit_mib=$limit"
[ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "Published size: $size MiB of the $limit MiB this repository may grow to on GitHub Pages." >>"$GITHUB_STEP_SUMMARY"
[ "$size" -le "$limit" ] || { echo "FAIL: the apps' repository is $size MiB, past $limit MiB: GitHub Pages serves 1 GB a site, so move it to another store (Cloudflare R2) before publishing again"; exit 1; }
