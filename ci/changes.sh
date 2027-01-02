#!/bin/sh
# Decides whether a change can affect the heavy CI jobs (CI speed-ups of
# 2026-10-16): the image build and boot tests ("Build and boot images") and
# the desktop tests ("Desktop tests"). A change that cannot touch them skips
# those jobs; the joined checks still report success. A draft runs the Rust
# checks only, unless it carries the label full-ci, or labels lane-NAME
# (lane-live, say) or part-NAME (part-B), which run those VM test lanes
# and those parts of the desktop tests alone: on images an
# earlier run of the pull request built, when everything changed since is
# test-side (`test_side`), so a test fix is proven in minutes; else
# on a new build. A draft never merges, and marking it ready runs
# everything, so one full run still comes before each merge.
#
#   sh ci/changes.sh               decide for this checkout (CI's first job)
#   sh ci/changes.sh --self-test   check the classification on fixed lists
#
# Reads EVENT, DRAFT, FULL_CI and LABELS (the pull request's, by spaces)
# from the environment, and for a pull request BASE_REF, ACTION, BEFORE,
# AFTER, HEAD_REF, HEAD_SHA and REPO (GH_TOKEN for gh), for a push REF.
# Prints images= (the VM tests run), desktop= (the desktop tests run),
# lanes= and parts= (which of them), asked= (the labels' lanes and parts,
# empty on a run of all), slot= (which of the queues of the test jobs this
# run waits in, "slot" below), reuse= and number= (the run whose
# images a lane run takes, and its run number, which numbered them; both
# empty when the images are built), tested= (on a push to main, the pull
# request's run that built and tested the same tree, whose build main
# publishes; number= is then its run number) and a reason line. Appends all but the reason to
# $GITHUB_OUTPUT, and a short Markdown section to $GITHUB_STEP_SUMMARY,
# when those variables are set and not empty.
set -eu

# kind PATH: prints the heavy jobs a changed PATH can affect: all (both),
# vm (the image build and its tests), desktop (the desktop tests) or none.
kind() {
	case "$1" in
	features/* | images/* | presets/* | design/* | crates/*/src/* | po/*) echo all ;;
	docs/* | *.md | book.toml | SUMMARY.md | theme/* | LICENSE | .github/workflows/release.yml | .github/workflows/monthly.yml | .github/workflows/runtime-spike.yml | ci/runtime-spike/* | .github/workflows/downloaded-tools.yml | ci/glibc-tools.sh | .github/workflows/alpine-apps.yml | .github/workflows/alpine-apps-publish.yml | ci/alpine-apps/* | .github/workflows/data-fs.yml | ci/data-fs.sh | .github/workflows/desktop-memory.yml | ci/desktop-memory.sh | .github/workflows/lightness.yml | ci/lightness.sh | ci/release-numbers.sh | ci/monthly.sh | ci/audit.sh | ci/audit-exceptions.toml | ci/site.sh | ci/one-place.sh | ci/seams.sh | ci/scripts-check.sh | ci/keys-check.sh | ci/defaults-diff.sh | ci/power-cut.py | ci/changes.sh) echo none ;;
	ci/boot-test.sh | ci/system-test.sh | ci/install-test.sh | ci/install-test/* | ci/ab-test.sh | ci/ab-test/* | ci/apps-test.sh | ci/apps-test/* | ci/flatpak-test.sh | ci/flatpak/* | ci/fleet-test.sh | ci/fleet/* | ci/server-test.sh | ci/server/* | ci/upgrade-test.sh | ci/upgrade-test/* | ci/updates-test.sh | ci/updates-test/* | ci/developer-test.sh | ci/developer-test/* | ci/vm-tests.sh | ci/sizes.sh | ci/https-serve.py | ci/initramfs-check.sh | ci/kernel-options.toml | ci/container-test.sh | ci/repro-check.sh | ci/keys-carried.sh | ci/release.sh | ci/channel.sh | ci/sign.sh | ci/package-report.sh | ci/bom.sh) echo vm ;;
	ci/desktop-part.sh | ci/smooth-compare.sh | ci/pr-pictures.sh | ci/basics-test.sh | ci/release-checklist.sh) echo desktop ;;
	*) echo all ;;
	esac
}

# decide: reads changed paths on standard input (one per line) and sets
# images, desktop and reason. Reads from a file, never from a pipe, so the
# variables stay set in this shell.
decide() {
	images=no
	desktop=no
	image_by=
	desktop_by=
	while IFS= read -r path; do
		[ -n "$path" ] || continue
		case $(kind "$path") in
		all)
			[ -n "$image_by" ] || image_by=$path
			[ -n "$desktop_by" ] || desktop_by=$path
			;;
		vm) [ -n "$image_by" ] || image_by=$path ;;
		desktop) [ -n "$desktop_by" ] || desktop_by=$path ;;
		esac
	done
	if [ -n "$image_by" ]; then images=yes; fi
	if [ -n "$desktop_by" ]; then desktop=yes; fi
	if [ "$images" = no ] && [ "$desktop" = no ]; then
		reason="only paths that cannot affect them changed"
		return 0
	fi
	img="images: none of the paths"
	if [ "$images" = yes ]; then img="images: $image_by"; fi
	dsk="desktop: none of the paths"
	if [ "$desktop" = yes ]; then dsk="desktop: $desktop_by"; fi
	reason="$img; $dsk"
}

# try WANT PATHS LABEL: runs decide on PATHS (words, one path each) and
# checks that images and desktop give WANT ("yes no" and so on).
try() {
	count=$((count + 1))
	printf '%s\n' $2 >"$tmp"
	decide <"$tmp"
	if [ "$images $desktop" = "$1" ]; then
		echo "PASS: $3 -> images=$images desktop=$desktop"
	else
		echo "FAIL: $3: wanted $1, got images=$images desktop=$desktop ($reason)"
		fails=$((fails + 1))
	fi
}

self_test() {
	tmp=$(mktemp)
	trap 'rm -f "$tmp"' EXIT
	count=0
	fails=0
	try "no no" "docs/ROADMAP.md" "docs/ROADMAP.md alone"
	try "no no" "crates/edel/AGENTS.md" "crates/edel/AGENTS.md"
	try "yes yes" "features/base.toml" "features/base.toml"
	try "yes yes" "features/x/README.md" "features/x/README.md"
	try "yes no" "ci/sizes.sh" "ci/sizes.sh"
	try "no yes" "ci/desktop-part.sh" "ci/desktop-part.sh"
	try "yes yes" "ci/sizes.sh ci/desktop-part.sh" "ci/sizes.sh and ci/desktop-part.sh"
	try "yes yes" ".github/workflows/ci.yml" ".github/workflows/ci.yml"
	try "yes yes" "Cargo.lock" "Cargo.lock"
	try "no no" "ci/runtime-spike/all.sh .github/workflows/runtime-spike.yml" "the app runtime spike alone"
	try "no no" "ci/glibc-tools.sh .github/workflows/downloaded-tools.yml" "the downloaded tools check alone"
	try "yes yes" "packages/ubuntu/packages.list" "a package repacked from Ubuntu's"
	try "no no" "ci/alpine-apps/build.sh .github/workflows/alpine-apps.yml .github/workflows/alpine-apps-publish.yml" "Alpine's own apps alone"
	try "no no" "ci/data-fs.sh .github/workflows/data-fs.yml" "the data filesystem measurement alone"
	try "no no" "" "empty input"
	# Which changes leave an earlier build's images good for a lane run.
	for case in "yes ci/desktop-test.sh ci/budgets.toml docs/ROADMAP.md" "no ci/desktop-test.sh ci/desktop/seed.toml" "no ci/build.sh" "no crates/edel/src/main.rs" "yes "; do
		count=$((count + 1))
		want=${case%% *}
		printf '%s\n' ${case#* } >"$tmp"
		if test_side <"$tmp"; then got=yes; else got=no; fi
		if [ "$got" = "$want" ]; then
			echo "PASS: test side only: ${case#* } -> $got"
		else
			echo "FAIL: test side only: ${case#* }: wanted $want, got $got"
			fails=$((fails + 1))
		fi
	done
	# Labels name lanes vm-tests.sh has and parts desktop-part.sh has, and
	# nothing else.
	count=$((count + 1))
	got=$(labelled lane "full-ci lane-live lane-system lane-nowhere part-B desktop" "$(sh ci/vm-tests.sh lanes)")
	if [ "$got" = "system live" ]; then
		echo "PASS: lane labels lane-live and lane-system -> $got"
	else
		echo "FAIL: lane labels: wanted system live, got $got"
		fails=$((fails + 1))
	fi
	count=$((count + 1))
	got=$(labelled part "part-D lane-live part-B part-Z" "$(sh ci/desktop-part.sh parts)")
	if [ "$got" = "B D" ]; then
		echo "PASS: part labels part-B and part-D -> $got"
	else
		echo "FAIL: part labels: wanted B D, got $got"
		fails=$((fails + 1))
	fi
	# Each archive vm-tests.sh packs has its own artifact in the workflow,
	# which the jobs reading it download by name.
	for name in $(sh ci/vm-tests.sh archives); do
		count=$((count + 1))
		if grep -q "name: edel-vm-images-$name\$" .github/workflows/ci.yml; then
			echo "PASS: the workflow uploads the archive $name"
		else
			echo "FAIL: .github/workflows/ci.yml has no step uploading edel-vm-images-$name, which vm-tests.sh packs"
			fails=$((fails + 1))
		fi
	done
	if [ "$fails" -gt 0 ]; then
		exit 1
	fi
	echo "PASS: changes.sh made $count checks"
}

# proven: true when a push to a pull request (BEFORE to AFTER) changed only
# paths that cannot affect the heavy jobs, and the run on BEFORE passed with
# the image build and every desktop part run, not skipped (faster PRs,
# 2026-10-17): a merge of main that only brought the roadmap's log, say.
# Anything it cannot read makes it false, so everything runs.
proven() {
	[ "${ACTION:-}" = synchronize ] && [ -n "${BEFORE:-}" ] && [ -n "${AFTER:-}" ] && [ -n "${REPO:-}" ] || return 1
	git fetch -q --depth=1 origin "$BEFORE" "$AFTER" 2>/dev/null || return 1
	git diff --name-only "$BEFORE" "$AFTER" >"$tmp" || return 1
	decide <"$tmp"
	[ "$images" = no ] && [ "$desktop" = no ] || return 1
	run=$(gh api "repos/$REPO/actions/runs?head_sha=$BEFORE&event=pull_request" \
		--jq '[.workflow_runs[] | select(.name == "CI" and .conclusion == "success")][0].id // empty' 2>/dev/null) || return 1
	[ -n "$run" ] || return 1
	ran=$(gh api "repos/$REPO/actions/runs/$run/jobs?per_page=100" \
		--jq '[.jobs[] | select(.name == "Build images" or (.name | startswith("Desktop part")))] | (length > 1 and all(.conclusion == "success"))' 2>/dev/null) || return 1
	[ "$ran" = true ]
}

# tested_by: true when a push to main is the merge of a pull request whose
# run built and tested this very tree, so main signs and publishes what
# that run built instead of building it again (CI speed-ups, asked by
# Alimardon on 2026-12-10). Sets tested and number to that run. The run
# is found by the artifact edel-tested-TREE its build job uploads (a pull
# request into main builds as main would, on the preview channel), and
# taken only when it is a pull_request run of this repository (no fork)
# on the commit main merged (HEAD^2), every job of the four checks a merge
# waits for passed with the image build and the desktop parts run, not
# skipped, and the artifacts sign, rehearse and publish take are still
# kept. Anything it cannot read makes it false, so everything runs.
tested_by() {
	[ "${EVENT:-}" = push ] && [ "${REF:-}" = refs/heads/main ] && [ -n "${REPO:-}" ] || return 1
	merged=$(git rev-parse -q --verify 'HEAD^2') || return 1
	tree=$(git rev-parse 'HEAD^{tree}') || return 1
	gh api "repos/$REPO/actions/artifacts?name=edel-tested-$tree&per_page=10" \
		--jq '.artifacts[] | select(.expired == false) | .workflow_run.id' >"$tmp.runs" 2>/dev/null || return 1
	while read -r id; do
		about=$(gh api "repos/$REPO/actions/runs/$id" \
			--jq '"\(.name) \(.event) \(.head_sha) \(.head_repository.full_name) \(.run_number)"' 2>/dev/null) || continue
		# shellcheck disable=SC2086 # five words, none with spaces
		set -- $about
		[ "$1" = CI ] || continue
		shift
		[ "$1" = pull_request ] && [ "$2" = "$merged" ] && [ "$3" = "$REPO" ] || continue
		passed=$(gh api "repos/$REPO/actions/runs/$id/jobs?per_page=100" --jq '
			([.jobs[] | select(.name as $n | ["Rust checks", "Build images", "Build and boot images", "Desktop tests", "Desktop on another distribution"] | any(. == $n))]
				| length == 5 and all(.conclusion == "success"))
			and ([.jobs[] | select(.name | startswith("VM tests ") or startswith("Desktop part "))]
				| length > 1 and all(.conclusion == "success"))' 2>/dev/null) || continue
		[ "$passed" = true ] || continue
		kept=$(gh api "repos/$REPO/actions/runs/$id/artifacts?per_page=100" \
			--jq '[.artifacts[] | select(.expired == false) | .name] as $kept | ["edel-lists", "edel-release", "edel-vm-images-fleet"] | all(. as $n | $kept | any(. == $n))' 2>/dev/null) || continue
		[ "$kept" = true ] || continue
		tested=$id number=$4
		rm -f "$tmp.runs"
		return 0
	done <"$tmp.runs"
	rm -f "$tmp.runs"
	return 1
}

# settled: true when a push to main changes nothing the heavy jobs could
# test since a commit of main whose run built (or took its pull request's
# build), tested and passed: a merge of docs, say, which until 2026-12-22
# built and tested all of main again, 11 times in three days. Walks back
# from HEAD over the merges that changed no more than that themselves. A
# run that failed there, or anything it cannot read, makes it false, so
# everything runs. Nothing is signed or published, as the build main last
# published holds the same.
settled() {
	[ "${EVENT:-}" = push ] && [ "${REF:-}" = refs/heads/main ] && [ -n "${REPO:-}" ] || return 1
	git fetch -q --depth=30 origin "$(git rev-parse HEAD)" 2>/dev/null || return 1
	git rev-list --first-parent --skip=1 --max-count=15 HEAD >"$tmp.commits" || return 1
	while read -r commit; do
		git diff --name-only "$commit" HEAD >"$tmp" || break
		decide <"$tmp"
		[ "$images" = no ] && [ "$desktop" = no ] || break
		about=$(gh api "repos/$REPO/actions/runs?head_sha=$commit&event=push&branch=main" \
			--jq '[.workflow_runs[] | select(.name == "CI")][0] | "\(.id) \(.conclusion)"' 2>/dev/null) || break
		case $about in
		*' success')
			run=${about% *}
			ran=$(gh api "repos/$REPO/actions/runs/$run/jobs?per_page=100" \
				--jq '[.jobs[] | select((.name == "Build images" or .name == "Sign the release") and .conclusion == "success")] | length' 2>/dev/null) || break
			[ "$ran" = 0 ] || {
				rm -f "$tmp.commits"
				return 0
			}
			;;
		# Replaced while it waited, or none: an older commit may tell.
		*' cancelled' | 'null null') ;;
		*) break ;;
		esac
	done <"$tmp.commits"
	rm -f "$tmp.commits"
	return 1
}

# test_side: true when every path on standard input is one of the tests'
# own scripts, run on the runner and held by no image, or cannot affect
# the heavy jobs, so images built before them still serve.
test_side() {
	while IFS= read -r path; do
		[ -n "$path" ] || continue
		case $path in
		ci/boot-test.sh | ci/system-test.sh | ci/install-test.sh | ci/ab-test.sh | ci/apps-test.sh | ci/flatpak-test.sh | ci/fleet-test.sh | ci/server-test.sh | ci/upgrade-test.sh | ci/upgrade-test/* | ci/updates-test.sh | ci/developer-test.sh | ci/desktop-test.sh | ci/iso-test.sh | ci/dev-box-files.sh | ci/vm-tests.sh | ci/vm.sh | ci/budgets.sh | ci/budgets.toml | ci/qmp.py | ci/serial.py | ci/https-serve.py) ;;
		*) case $(kind "$path") in none | desktop) ;; *) return 1 ;; esac ;;
		esac
	done
}

# labelled KIND LABELS NAMES: those of NAMES that a label KIND-NAME asks
# for, by spaces, in NAMES's order; labels naming none are left out.
labelled() {
	for name in $3; do
		case " $2 " in
		*" $1-$name "*) printf '%s ' "$name" ;;
		esac
	done | sed 's/ $//'
}

# reusable: sets reuse and number to the newest run of this pull request's
# branch, in the last 20 hours (its archives are kept a day), whose image
# build passed and whose commit differs from HEAD_SHA in test-side paths
# only. False when there is none, or anything cannot be read.
reusable() {
	[ -n "${HEAD_REF:-}" ] && [ -n "${HEAD_SHA:-}" ] && [ -n "${REPO:-}" ] || return 1
	since=$(date -u -d '20 hours ago' +%Y-%m-%dT%H:%M:%SZ 2>/dev/null) || return 1
	gh api "repos/$REPO/actions/runs?branch=$HEAD_REF&event=pull_request&per_page=20" \
		--jq ".workflow_runs[] | select(.name == \"CI\" and .created_at >= \"$since\") | \"\\(.id) \\(.run_number) \\(.head_sha)\"" \
		>"$tmp.runs" 2>/dev/null || return 1
	while read -r id n sha; do
		built=$(gh api "repos/$REPO/actions/runs/$id/jobs?per_page=100" \
			--jq '[.jobs[] | select(.name == "Build images" and .conclusion == "success")] | length' 2>/dev/null) || continue
		[ "$built" = 1 ] || continue
		git fetch -q --depth=1 origin "$sha" "$HEAD_SHA" 2>/dev/null || continue
		git diff --name-only "$sha" "$HEAD_SHA" >"$tmp" 2>/dev/null || continue
		if test_side <"$tmp"; then
			reuse=$id number=$n
			rm -f "$tmp.runs"
			return 0
		fi
	done <"$tmp.runs"
	rm -f "$tmp.runs"
	return 1
}

if [ "${1:-}" = --self-test ]; then
	self_test
	exit 0
fi

tmp=$(mktemp)
trap 'rm -f "$tmp"' EXIT

# Lanes of the VM tests, read from ci/vm-tests.sh, as a JSON array.
names=$(sh ci/vm-tests.sh lanes)
json() {
	printf '%s\n' $1 | awk 'NF { s = s (n++ ? "," : "") "\"" $1 "\"" } END { print "[" s "]" }'
}
lanes=$(json "$names")
reuse=''
number=''
tested=''
all_parts=$(sh ci/desktop-part.sh parts)
parts=$(json "$all_parts")
asked_lanes=$(labelled lane "${LABELS:-}" "$names")
asked_parts=$(labelled part "${LABELS:-}" "$all_parts")
asked=''
# slot: every lane and part has two queues over the whole repository, and
# a run's jobs wait in the ones its number names (the workflow's
# concurrency groups), so at most two runs test at once and the rest wait
# for them, leaving runners for other work. The one owner of how many.
slot=$((${GITHUB_RUN_NUMBER:-0} % 2))

if tested_by; then
	images=no
	desktop=no
	reason="run $tested (number $number) built and tested this same tree, the pull request's merge, so this run signs, rehearses and publishes what it built"
elif settled; then
	reason="nothing the heavy jobs could test changed since main's commit $commit, whose run $run passed"
elif [ "${EVENT:-}" != pull_request ]; then
	images=yes
	desktop=yes
	reason="a push or a tag runs everything"
elif [ "${DRAFT:-}" = true ] && [ "${FULL_CI:-}" != true ] && [ -n "$asked_lanes$asked_parts" ]; then
	asked="${asked_lanes:+VM lanes $asked_lanes}${asked_lanes:+${asked_parts:+, }}${asked_parts:+desktop parts $asked_parts}"
	on="a new build (no run of the last 20 hours built images that still serve)"
	if reusable; then on="the images run $reuse built, as only test-side paths changed since"; fi
	images=no
	desktop=no
	if [ -n "$asked_lanes" ]; then images=yes; fi
	if [ -n "$asked_parts" ]; then desktop=yes; fi
	lanes=$(json "$asked_lanes")
	parts=$(json "$asked_parts")
	reason="a draft labelled for $asked runs them alone, on $on"
elif [ "${DRAFT:-}" = true ] && [ "${FULL_CI:-}" != true ]; then
	images=no
	desktop=no
	reason="a draft runs Rust checks only; mark it ready, or add the label full-ci and push, for the rest (or lane-NAME for one VM test lane, part-NAME for one desktop part)"
	# A pull request into a kept release/* branch (M8.5) is not a lane's
	# step: it changes a release, so it runs everything, as into main.
elif [ -n "${BASE_REF:-}" ] && [ "$BASE_REF" != main ] && [ "${BASE_REF#release/}" = "$BASE_REF" ]; then
	images=no
	desktop=no
	reason="a step into the lane branch $BASE_REF runs Rust checks only; the lane's pull request to main runs the rest"
elif proven; then
	images=no
	desktop=no
	reason="only paths that cannot affect them changed since $BEFORE, whose full run passed"
elif ! git rev-parse --verify -q HEAD^1 >/dev/null; then
	images=yes
	desktop=yes
	reason="the base commit is not here, so everything runs"
else
	# CI checks out the merge commit (fetch-depth 2), so HEAD^1 is the base.
	git diff --name-only HEAD^1 HEAD >"$tmp"
	decide <"$tmp"
fi

outputs() {
	printf '%s\n' "images=$images" "desktop=$desktop" "lanes=$lanes" "parts=$parts" "asked=$asked" \
		"slot=$slot" "reuse=$reuse" "number=$number" "tested=$tested"
}
outputs
echo "reason: $reason"
if [ -n "${GITHUB_OUTPUT:-}" ]; then
	outputs >>"$GITHUB_OUTPUT"
fi
if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
	{
		echo "### What this change can affect"
		echo
		echo "- Image build and boot tests: $images"
		echo "- Desktop tests: $desktop"
		echo "- Reason: $reason"
	} >>"$GITHUB_STEP_SUMMARY"
fi
