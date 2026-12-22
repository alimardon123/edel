#!/bin/sh
# pr-pictures.sh (roadmap M8.79): publishes the desktop tests' screenshots to
# the pull request's Artifacts tab. CI runs it after the four "Desktop part"
# jobs, with their artifacts (edel-desktop-test-A, -B, ...) downloaded into
# DIR. Each part's pictures become Markdown pages of at most 50 pictures (the
# extension's limit of 50 --attach per publish), tied to the pull request's
# head commit. Each page goes up with GitHub's own extension gh-pr-artifact,
# which uploads the pictures (pull request artifacts are a public preview).
#
# Usage:
#   sh ci/pr-pictures.sh DIR          publish (CI)
#   sh ci/pr-pictures.sh --plan DIR   write the pages, print the publish commands
#   sh ci/pr-pictures.sh --self-test  check the page splitting on a fixed tree
#
# Plan and publish read PR (the pull request number), SHA (the 40 hex head
# commit), GITHUB_REPOSITORY (owner/repo) and RUN_URL (the CI run, optional).
# Publish needs gh, the extension, a GH_TOKEN with contents: write and
# pull-requests: write, and the pull request artifacts preview turned on for
# the repository. Pictures must never fail CI: a page that cannot be published
# prints a warning, the script goes on, and it exits 0 after the publish
# attempts. One function does the page splitting for publish, plan and the
# self-test.
#
# A picture taken again by a later case is listed under that later case only.
# A case that fails lists nothing (desktop-test.sh writes its lines after the
# case passes), so a picture it took again stays under the earlier case.
set -eu

# GitHub's own extension for pull request artifacts (the preview). The release
# read on 2026-12-21 is v0.5.1; change it only in a reviewed change.
extension=github/gh-pr-artifact
extension_version=v0.5.1
extension_checked=no

# The extension takes at most this many --attach per publish.
max_pictures=50

mode=publish
work=''
pages_total=0
pages_ok=0

usage() {
	echo "usage: sh ci/pr-pictures.sh DIR | --plan DIR | --self-test" >&2
	exit 2
}

fail() {
	echo "FAIL: the self-test $1" >&2
	exit 1
}

# ensure_extension installs the extension once, before the first publish. When
# it cannot be installed, nothing is published and the script exits 0.
ensure_extension() {
	if [ "$extension_checked" = yes ]; then
		return 0
	fi
	extension_checked=yes
	if gh pr-artifact --help >/dev/null 2>&1; then
		return 0
	fi
	if gh extension install "$extension" --pin "$extension_version"; then
		return 0
	fi
	echo "::warning title=Desktop pictures::could not install the $extension extension ($extension_version), so no pictures were published; they are still in the run's edel-desktop-test-* artifacts"
	exit 0
}

# do_part PDIR X makes the pages of part X from PDIR (its desktop-test/
# directory) and publishes or plans each one. The pictures come first from the
# case lines of pictures, in the order the cases ran, then every other picture
# of the directory under the case "other".
do_part() {
	pdir=$1
	x=$2
	listed=$work/listed
	named=$work/named
	pairs=$work/pairs
	assign=$work/assign
	: >"$listed"
	: >"$named"
	: >"$pairs"
	if [ -f "$pdir/pictures" ]; then
		while IFS= read -r line || [ -n "$line" ]; do
			if [ -z "$line" ]; then
				continue
			fi
			c=${line%% *}
			n=${line#* }
			printf '%s\n' "$n" >>"$named"
			if [ -f "$pdir/$n" ]; then
				printf '%s %s\n' "$c" "$n" >>"$listed"
			fi
		done <"$pdir/pictures"
	fi
	# A picture listed under more than one case keeps the last case and the
	# position of its last line.
	awk '
	{ c[NR] = $1; n[NR] = $2; last[$2] = NR }
	END { for (i = 1; i <= NR; i++) if (last[n[i]] == i) print c[i], n[i] }
	' "$listed" >"$pairs"
	for f in "$pdir"/*.png; do
		if [ ! -f "$f" ]; then
			continue
		fi
		b=${f##*/}
		if ! grep -qxF -- "$b" "$named"; then
			printf 'other %s\n' "$b" >>"$pairs"
		fi
	done
	if [ ! -s "$pairs" ]; then
		echo "pr-pictures: part $x has no pictures"
		return 0
	fi
	# Fill a page case by case. A case that does not fit in what is left starts
	# a new page, unless the page is empty. A page is full at max_pictures, so
	# a case longer than that is split across pages.
	awk -v max="$max_pictures" '
	{ c[NR] = $1; n[NR] = $2 }
	END {
		page = 1; used = 0; i = 1
		while (i <= NR) {
			j = i
			while (j < NR && c[j + 1] == c[i]) j++
			if (used > 0 && used + (j - i + 1) > max) { page++; used = 0 }
			for (k = i; k <= j; k++) {
				if (used == max) { page++; used = 0 }
				print page, c[k], n[k]
				used++
			}
			i = j + 1
		}
	}
	' "$pairs" >"$assign"
	pages=$(awk '{ p = $1 } END { print p + 0 }' "$assign")
	pages_total=$((pages_total + pages))
	p=1
	while [ "$p" -le "$pages" ]; do
		if [ "$pages" -eq 1 ]; then
			name="Desktop pictures $x"
		else
			name="Desktop pictures $x $p"
		fi
		write_page "$pdir" "$x" "$p"
		publish_page "$pdir" "$x" "$p" "$name"
		p=$((p + 1))
	done
}

# write_page PDIR X P writes page P of part X as PDIR/page-P.md, from the
# assignment file. A case's heading repeats on each page its pictures reach.
write_page() {
	pdir=$1
	x=$2
	p=$3
	body=$work/body
	cases=0
	pics=0
	prev=''
	: >"$body"
	while read -r pg c n; do
		if [ "$pg" != "$p" ]; then
			continue
		fi
		if [ "$c" != "$prev" ]; then
			cases=$((cases + 1))
			prev=$c
			if [ "$c" = other ]; then
				printf '## Not from a finished case\n\n' >>"$body"
			else
				printf '## %s\n\n' "$c" >>"$body"
			fi
		fi
		printf '![%s: %s](./%s)\n\n' "$c" "$n" "$n" >>"$body"
		pics=$((pics + 1))
	done <"$assign"
	sha7=${SHA%"${SHA#???????}"}
	{
		printf '# Desktop pictures, part %s\n\n' "$x"
		if [ -n "${RUN_URL:-}" ]; then
			printf 'Taken by the desktop tests on commit %s. Cases on this page: %s. Pictures: %s. [The CI run](%s).\n\n' "$sha7" "$cases" "$pics" "$RUN_URL"
		else
			printf 'Taken by the desktop tests on commit %s. Cases on this page: %s. Pictures: %s.\n\n' "$sha7" "$cases" "$pics"
		fi
		cat "$body"
	} >"$pdir/page-$p.md"
}

# publish_page PDIR X P NAME publishes page P, or in plan mode prints its
# command. The publish runs in the part's desktop-test/ directory, so that
# ./NAME.png resolves next to the page. It counts in pages_ok when it works.
publish_page() {
	pdir=$1
	x=$2
	p=$3
	name=$4
	if [ "$mode" = publish ]; then
		ensure_extension
	fi
	if (
		cd "$pdir" || exit 1
		set --
		while read -r pg c n; do
			if [ "$pg" = "$p" ]; then
				set -- "$@" --attach "./$n"
			fi
		done <"$assign"
		if [ "$mode" = plan ]; then
			printf 'plan: gh pr-artifact publish "%s" -R "%s" --name "%s" --body-file page-%s.md --commit "%s" %s\n' "$PR" "$GITHUB_REPOSITORY" "$name" "$p" "$SHA" "$*"
			exit 0
		fi
		gh pr-artifact publish "$PR" -R "$GITHUB_REPOSITORY" --name "$name" --body-file "page-$p.md" --commit "$SHA" "$@"
	); then
		pages_ok=$((pages_ok + 1))
	elif [ "$mode" = publish ]; then
		echo "::warning title=Desktop pictures::$name was not published (GitHub's pull request artifacts preview may be off for this repository, or the token lacks contents: write and pull-requests: write); the pictures are still in the run's edel-desktop-test-$x artifact"
	fi
}

# run_all DIR does every part directory under DIR, in sorted order, then
# prints the summary.
run_all() {
	dir=$1
	pages_total=0
	pages_ok=0
	for part in "$dir"/edel-desktop-test-*; do
		pdir=$part/desktop-test
		if [ ! -d "$pdir" ]; then
			continue
		fi
		x=${part##*/edel-desktop-test-}
		do_part "$pdir" "$x"
	done
	if [ "$mode" = plan ]; then
		echo "pr-pictures: planned $pages_total pages"
		return 0
	fi
	echo "pr-pictures: published $pages_ok of $pages_total pages"
	if [ "$pages_ok" -gt 0 ] && [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
		printf '%s\n' "- Desktop pictures: $pages_ok pages on the pull request's Artifacts tab" >>"$GITHUB_STEP_SUMMARY"
	fi
}

# The self-test helpers read a page: the number of pictures, the headings
# joined with |, and the heading above the first line holding a text.
pictures_in() {
	awk '/^!\[/ { n++ } END { print n + 0 }' "$1"
}

heads() {
	awk '/^## / { printf "%s%s", sep, $0; sep = "|" }' "$1"
}

under() {
	awk -v pat="$2" '/^## / { h = $0 } index($0, pat) { print h }' "$1"
}

self_test() {
	tmp=$(mktemp -d)
	trap 'rm -rf "$tmp"' EXIT
	work=$tmp/work
	mkdir "$work"
	mode=plan
	PR=1
	SHA=''
	i=0
	while [ "$i" -lt 40 ]; do
		SHA="${SHA}a"
		i=$((i + 1))
	done
	GITHUB_REPOSITORY=o/r
	RUN_URL=''

	parts=$tmp/parts
	pa=$parts/edel-desktop-test-A/desktop-test
	pb=$parts/edel-desktop-test-B/desktop-test
	mkdir -p "$pa/first" "$pb"
	: >"$pa/first/old.png"
	: >"$pa/stray.png"
	: >"$pa/one-1.png"
	: >"$pa/one-2.png"
	: >"$pa/again.png"
	: >"$pa/two-1.png"
	i=1
	while [ "$i" -le 53 ]; do
		: >"$pa/big-$(printf '%02d' "$i").png"
		i=$((i + 1))
	done
	{
		printf 'one one-1.png\n'
		printf 'one one-2.png\n'
		printf 'one again.png\n'
		i=1
		while [ "$i" -le 53 ]; do
			printf 'big big-%02d.png\n' "$i"
			i=$((i + 1))
		done
		printf 'two again.png\n'
		printf 'two two-1.png\n'
		printf 'two gone.png\n'
	} >"$pa/pictures"

	out=$tmp/out
	run_all "$parts" >"$out"

	grep -qx 'pr-pictures: planned 3 pages' "$out" || fail "A should give 3 pages in all"
	for n in 1 2 3; do
		grep -qF -- "--name \"Desktop pictures A $n\"" "$out" || fail "page $n is not named Desktop pictures A $n"
	done
	grep -qF 'part B has no pictures' "$out" || fail "part B should say it has no pictures"
	if grep -qF old.png "$out"; then
		fail "first/old.png was published"
	fi

	attach=$(awk '/^plan: / { lines++; c = 0; for (i = 1; i <= NF; i++) if ($i == "--attach") c++; total += c; if (c > 50) over++ } END { print lines + 0, total + 0, over + 0 }' "$out")
	[ "$attach" = "3 58 0" ] || fail "the plan lines hold $attach (lines, attachments, over 50), not 3 58 0"

	p1=$pa/page-1.md
	p2=$pa/page-2.md
	p3=$pa/page-3.md
	[ "$(pictures_in "$p1")" = 2 ] || fail "page 1 holds $(pictures_in "$p1") pictures, not 2"
	[ "$(pictures_in "$p2")" = 50 ] || fail "page 2 holds $(pictures_in "$p2") pictures, not 50"
	[ "$(pictures_in "$p3")" = 6 ] || fail "page 3 holds $(pictures_in "$p3") pictures, not 6"
	grep -qF 'Pictures: 50.' "$p2" || fail "page 2 does not say it holds 50 pictures"
	[ "$(heads "$p1")" = "## one" ] || fail "page 1 headings are $(heads "$p1")"
	[ "$(heads "$p2")" = "## big" ] || fail "page 2 headings are $(heads "$p2")"
	[ "$(heads "$p3")" = "## big|## two|## Not from a finished case" ] || fail "page 3 headings are $(heads "$p3")"
	[ "$(under "$p3" big-53.png)" = "## big" ] || fail "big-53.png is not under ## big on page 3"
	[ "$(under "$p3" again.png)" = "## two" ] || fail "again.png is not under ## two on page 3"
	[ "$(under "$p3" stray.png)" = "## Not from a finished case" ] || fail "stray.png is not under the not-from-a-finished-case heading"
	again_pages=$(awk '{ if (index($0, "again.png")) n++ } END { print n + 0 }' "$p1" "$p2" "$p3")
	[ "$again_pages" = 1 ] || fail "again.png is on $again_pages pages, not 1"

	echo "pr-pictures self-test: ok"
}

main() {
	if [ "$#" -eq 1 ] && [ "$1" = --self-test ]; then
		self_test
		return 0
	fi
	mode=publish
	if [ "$#" -ge 1 ] && [ "$1" = --plan ]; then
		mode=plan
		shift
	fi
	if [ "$#" -ne 1 ]; then
		usage
	fi
	case $1 in
	-*) usage ;;
	esac
	dir=$1
	if [ ! -d "$dir" ]; then
		echo "pr-pictures: $dir is not a directory" >&2
		exit 2
	fi
	if [ -z "${PR:-}" ]; then
		echo "pr-pictures: not a pull request, nothing to publish"
		exit 0
	fi
	if [ -z "${GITHUB_REPOSITORY:-}" ]; then
		echo "pr-pictures: GITHUB_REPOSITORY is not set" >&2
		exit 1
	fi
	sha=${SHA:-}
	valid=yes
	if [ "${#sha}" -ne 40 ]; then
		valid=no
	fi
	case $sha in
	*[!0-9a-f]*) valid=no ;;
	esac
	if [ "$valid" = no ]; then
		echo "pr-pictures: SHA must be the 40 lowercase hex digits of the head commit" >&2
		exit 1
	fi
	work=$(mktemp -d)
	trap 'rm -rf "$work"' EXIT
	run_all "$dir"
	return 0
}

main "$@"
exit 0
