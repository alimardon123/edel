#!/bin/sh
# Our own measured numbers on a release's page (roadmap M8.78): the table
# of the workflow "Lightness" (M10.7) or "Desktop memory" (M8.36), with
# what it says and how it was read, for the run's summary and for the
# release's notes, so the words are written once.
#
#   sh ci/release-numbers.sh table KIND DIR       print KIND's section with
#                                                 every system's rows, from
#                                                 DIR/SYSTEM.md; KIND is lightness
#                                                 or desktop-memory
#   sh ci/release-numbers.sh add KIND TAG DIR URL put KIND's section into
#                                                 the notes of release TAG,
#                                                 in the place of the one an
#                                                 earlier run left, from
#                                                 DIR/SYSTEM.md of every system,
#                                                 naming the run at URL
#   sh ci/release-numbers.sh --self-test          prove both on planted rows
#
# add writes nothing unless every system was measured, in every size, and
# Edel OS's rows are numbers of the version TAG names: a run that failed
# leaves the notes as they were and says so in its summary. Another
# system's cell may say "not shown" (ci/desktop-memory.sh). add needs gh
# with GH_TOKEN allowed to write contents, and GITHUB_REPOSITORY.
set -eu

usage() {
	echo "usage: sh ci/release-numbers.sh table KIND DIR|add KIND TAG DIR URL|--self-test" >&2
	exit 2
}

# kind KIND: its systems, in the table's order; the rows each one has; the
# columns; the section's title and the words over the table.
kind() {
	case "$1" in
	lightness)
		systems="edel alpine debian" rows=1
		title="Measured: the server beside Alpine and Debian"
		words="One QEMU machine for every system: 512 MiB, 2 processors, UEFI, no screen. With more memory than that Linux also keeps a reserve free for itself, about 100 MiB at 1 GiB, which a system would seem to use. Memory is MemTotal less MemAvailable, in MiB, from the guest's virtio balloon driver, two minutes after the console's first prompt. On disk is the root file system's used space; Alpine's virt image runs from memory, so its whole image is its system; Edel OS's download also carries the desktop, which does not start without a screen and is not counted on disk. The processor at idle is the QEMU process's time over that minute, in percent of one processor, QEMU's own share included."
		columns="System | Download (MiB) | On disk (MiB) | Seconds to the first prompt | Memory at idle (MiB) | Processor at idle (%)"
		;;
	desktop-memory)
		systems="edel ubuntu fedora" rows=3
		title="Measured: the desktop's memory beside Ubuntu and Fedora"
		words="One QEMU machine for every system: 2 processors, UEFI, a screen drawn in software, each system's live desktop started from its own download, with the memory the table says. In use is MemTotal less MemAvailable, in MiB, from the guest's virtio balloon driver: idle after five minutes untouched (Edel OS's counted once it has fetched its default apps, which its download leaves out), then with Firefox playing a video. \"Not shown\" means that the screen did not show the desktop, or the video, at that moment, so the number would not be that of one; the pictures are with the run."
		columns="System | The machine's memory (MiB) | Idle desktop (MiB) | With Firefox and a video (MiB) | Peak (MiB)"
		;;
	*)
		echo "FAIL: there is no table $1; the tables are lightness and desktop-memory" >&2
		exit 2
		;;
	esac
}

# table KIND DIR: the section, from its heading to its last row.
table() {
	kind "$1"
	printf '## %s\n\n%s\n\n| %s |\n|%s\n' "$title" "$words" "$columns" \
		"$(printf '%s' "$columns" | sed 's/[^|]*|/---|/g; s/|[^|]*$/|---|/')"
	for system in $systems; do
		[ ! -s "$2/$system.md" ] || cat "$2/$system.md"
	done
}

# wrong_row EDEL FILE: the first of FILE's rows that is not a system's name
# and one number for each other column, or nothing. Only another system's
# cell (EDEL is no) may say "not shown".
wrong_row() {
	awk -F ' *[|] *' -v edel="$1" -v want="$(printf '%s' "$columns" | awk -F '|' '{ print NF }')" '
		{
			ok = NF == want + 2 && $1 == "" && $NF == "" && $2 ~ /^[A-Za-z0-9][A-Za-z0-9 ().,_+-]*$/
			for (i = 3; ok && i <= want + 1; i++)
				ok = $i ~ /^[0-9]+([.][0-9]+)?$/ || (edel == "no" && $i == "not shown")
			if (!ok) { print; exit }
		}' "$2"
}

# refuse WHY: says why the notes stay as they were, in the log and the
# run's summary, and fails.
refuse() {
	said="The notes of $tag stay as they were: $1."
	echo "FAIL: $said"
	[ -z "${GITHUB_STEP_SUMMARY:-}" ] || printf '### The release notes\n\n%s\n' "$said" >>"$GITHUB_STEP_SUMMARY"
	exit 1
}

add() {
	name=$1 tag=$2 dir=$3 url=$4
	kind "$name"
	work=$(mktemp -d)
	trap 'rm -rf "$work"' EXIT
	for system in $systems; do
		results=$dir/$system.md
		[ -s "$results" ] || refuse "$system was not measured"
		[ "$(wc -l <"$results")" -eq "$rows" ] || refuse "$system has $(wc -l <"$results") rows, not $rows"
		ours=no
		[ "$system" != edel ] || ours=yes
		wrong=$(wrong_row "$ours" "$results")
		[ -z "$wrong" ] || refuse "$system has a row without its numbers, $wrong"
		if [ "$ours" = yes ] && grep -vqF "| Edel OS ${tag#v} |" "$results"; then
			refuse "the run did not measure ${tag#v}, but $(head -n 1 "$results")"
		fi
	done
	release=repos/$GITHUB_REPOSITORY/releases
	id=$(gh api "$release/tags/$tag" --jq .id) || refuse "GitHub has no published release $tag"
	gh api "$release/$id" --jq '.body // ""' >"$work/old" || refuse "its notes could not be read"
	{
		# The notes without this table, ended by one empty line.
		awk -v begin="<!-- numbers: $name -->" -v end="<!-- end of numbers: $name -->" '
			{ line = $0; sub(/\r$/, "", line) }
			line == begin { skip = 1 }
			!skip { for (; empty > 0; empty--) print ""; if (line == "") empty = 1; else print line }
			line == end { skip = 0 }' "$work/old"
		printf '\n<!-- numbers: %s -->\n' "$name"
		table "$name" "$dir"
		printf '\nRead by [this run](%s), with its logs; the script is `ci/%s.sh`, which anyone can run again.\n' "$url" "$name"
		printf '<!-- end of numbers: %s -->\n' "$name"
	} >"$work/new"
	gh api -X PATCH "$release/$id" -F "body=@$work/new" >/dev/null || refuse "GitHub did not take the new ones"
	said="The table is in the notes of $tag."
	echo "$said"
	[ -z "${GITHUB_STEP_SUMMARY:-}" ] || printf '### The release notes\n\n%s\n' "$said" >>"$GITHUB_STEP_SUMMARY"
}

self_test() {
	mkdir -p out
	test=$PWD/$(mktemp -d out/release-numbers-test.XXXXXX)
	trap 'rm -rf "$test"' EXIT
	bad() {
		echo "FAIL: release-numbers self-test: $1"
		[ ! -s "$test/said" ] || cat "$test/said"
		exit 1
	}
	# A gh that keeps the notes of one release, v1.2, in a file.
	mkdir "$test/bin"
	cat >"$test/bin/gh" <<-'GH'
		#!/bin/sh
		case "$*" in
		"api repos/o/r/releases/tags/v1.2 --jq .id") echo 7 ;;
		"api repos/o/r/releases/7 --jq"*) cat "$NOTES" ;;
		"api -X PATCH repos/o/r/releases/7 -F body=@"*) cp "${6#body=@}" "$NOTES" ;;
		*) echo "gh: not found: $*" >&2; exit 1 ;;
		esac
	GH
	chmod +x "$test/bin/gh"
	PATH=$test/bin:$PATH
	export PATH NOTES="$test/notes" GITHUB_REPOSITORY=o/r GITHUB_STEP_SUMMARY="$test/summary"
	printf '# Try it\r\n\r\nStart it.\r\n' >"$NOTES"
	: >"$test/summary"
	plant() {
		mkdir -p "$test/in/${1%-*}"
		printf '%s\n' "$2" >"$test/in/${1%-*}/${1##*-}.md"
	}
	plant lightness-edel '| Edel OS 1.2 | 900 | 300 | 5 | 72 | 0.4 |'
	plant lightness-alpine '| Alpine 3.25.0 (virt) | 66 | 66 | 9 | 60 | 0.3 |'
	plant lightness-debian '| Debian 13 (nocloud) | 400 | 900 | 12 | 110 | 0.5 |'
	plant desktop-memory-edel '| Edel OS 1.2 | 4096 | 370 | 850 | 900 |
| Edel OS 1.2 | 1536 | 362 | 831 | 861 |
| Edel OS 1.2 | 1024 | 330 | 725 | 806 |'
	plant desktop-memory-ubuntu '| Ubuntu 26.04.1 | 4096 | 1500 | 1900 | 2000 |
| Ubuntu 26.04.1 | 1536 | not shown | not shown | not shown |
| Ubuntu 26.04.1 | 1024 | not shown | not shown | not shown |'
	plant desktop-memory-fedora '| Fedora Workstation 44-1.7 | 4096 | 1200 | 1700 | 1800 |
| Fedora Workstation 44-1.7 | 1536 | 888 | not shown | not shown |
| Fedora Workstation 44-1.7 | 1024 | not shown | not shown | not shown |'
	run() {
		(add "$1" "$2" "$test/in/$1" "https://example.org/runs/$3") >"$test/said" 2>&1
	}

	# (1) Both tables, then one again: each once, the newest run named, and
	# the words before them kept.
	run lightness v1.2 1 || bad "the lightness table was refused"
	run desktop-memory v1.2 2 || bad "the desktop memory table was refused"
	run lightness v1.2 3 || bad "the lightness table was refused the second time"
	[ "$(head -n 3 "$NOTES")" = "$(printf '# Try it\n\nStart it.')" ] || bad "the notes' own words changed"
	[ "$(grep -c '^## Measured: the server' "$NOTES")" = 1 ] || bad "the lightness table is not there once"
	[ "$(grep -c '^## Measured: the desktop' "$NOTES")" = 1 ] || bad "the desktop memory table is not there once"
	[ "$(grep -c '^| Ubuntu' "$NOTES")" = 3 ] || bad "Ubuntu's rows are not all there"
	! grep -q 'runs/1)' "$NOTES" || bad "the first run is still named"
	grep -q 'runs/2)' "$NOTES" && grep -q 'runs/3)' "$NOTES" || bad "a run is not named"
	[ "$(grep -A 1 '^| System | Download' "$NOTES" | tail -n 1)" = '|---|---|---|---|---|---|' ] || bad "the table has no rule under its head"
	echo "PASS: both tables are in the notes once, each with its newest run"

	# (2) What a failed run leaves: the notes as they were, and why.
	cp "$NOTES" "$test/before"
	keeps() {
		if run "$1" "$2" 4; then bad "$3 was taken"; fi
		cmp -s "$NOTES" "$test/before" || bad "$3 changed the notes"
		tail -n 1 "$test/summary" | grep -q "The notes of $2 stay as they were: $4" || bad "$3 is not said in the summary"
		echo "PASS: $3 leaves the notes as they were"
	}
	rm "$test/in/lightness/debian.md"
	keeps lightness v1.2 "a system not measured" "debian was not measured"
	plant desktop-memory-fedora '| Fedora Workstation 44-1.7 | 4096 | 1200 | 1700 | 1800 |'
	keeps desktop-memory v1.2 "a size not measured" "fedora has 1 rows, not 3"
	plant lightness-debian '| Debian 13 (nocloud) | 400 | 900 | none | none | none |'
	keeps lightness v1.2 "a missing number" "debian has a row without its numbers"
	plant lightness-edel '| Edel OS 1.2 | 900 | 300 | 5 | not shown | 0.4 |'
	keeps lightness v1.2 "a number of ours not shown" "edel has a row without its numbers"
	plant lightness-edel '| Edel OS 1.1 | 900 | 300 | 5 | 72 | 0.4 |'
	keeps lightness v1.2 "another version's numbers" "the run did not measure 1.2"
	plant lightness-edel '| Edel OS 1.3 | 900 | 300 | 5 | 72 | 0.4 |'
	plant lightness-debian '| Debian 13 (nocloud) | 400 | 900 | 12 | 110 | 0.5 |'
	keeps lightness v1.3 "a release that is not there" "GitHub has no published release v1.3"
	echo "release-numbers self-test: ok"
}

case "${1:-}" in
table)
	[ $# -eq 3 ] || usage
	table "$2" "$3"
	;;
add)
	[ $# -eq 5 ] || usage
	add "$2" "$3" "$4" "$5"
	;;
--self-test) self_test ;;
*) usage ;;
esac
