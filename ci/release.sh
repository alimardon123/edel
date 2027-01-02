#!/bin/sh
# Publishes the release ci/build.sh made in out/release/ and out/channel/
# (roadmap M3.4), or with dry-run checks it and shows what it would do.
#
#   sh ci/release.sh dry-run|publish TAG
#
# Each release is two (2026-12-10): TAG, what a person downloads and the
# list machines read, and TAG-parts, what that list names (see below).
# TAG preview replaces the files of the `preview` and `preview-parts`
# pre-releases, which every merge to main updates in place, unless the
# preview there is newer. TAG v* makes a draft release TAG and a draft
# pre-release TAG-parts; publishing the draft is Alimardon's step, and then
# .github/workflows/release.yml publishes TAG-parts and copies TAG's
# release.toml to gh-pages as the stable channel's list. Publishing
# needs gh with GH_TOKEN allowed to write contents, and a release signed
# with the release key, never a throwaway one (docs/RELEASE.md). A tag's
# draft waits for the release checklist (M8.7): publish makes no draft until
# ci/release-checklist.sh gather has made its ready file, attaches the preset
# pictures and defaults.diff, and opens the checklist issue.
set -eu
mode=${1:-} tag=${2:-}
case "$mode" in
dry-run | publish) ;;
*)
	echo "usage: sh ci/release.sh dry-run|publish preview|vVERSION" >&2
	exit 2
	;;
esac
checklist=${EDEL_CHECKLIST_OUT:-out/release-checklist}
if [ "$mode" = publish ]; then
	case "$tag" in
	v*)
		[ -e "$checklist/ready" ] || {
			echo "FAIL: the release checklist is not ready (ci/release-checklist.sh gather): no draft release is made"
			exit 1
		}
		;;
	esac
fi
# The lists come from ci/build.sh; their signatures from ci/sign.sh, in a
# job of its own after the build (M3.7), so a dry run in the build checks
# the lists without them and only publish needs them.
need="out/release/release.toml out/channel/release.toml"
if [ "$mode" = publish ]; then
	need="$need out/release/release.toml.sig out/channel/release.toml.sig out/channel/signer"
fi
for file in $need; do
	[ -s "$file" ] || {
		echo "FAIL: $file is missing; ci/build.sh makes the lists and ci/sign.sh their signatures"
		exit 1
	}
done
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' out/release/release.toml)
signer=$(cat out/channel/signer 2>/dev/null || echo "no")
if [ "$mode" = publish ] && [ "$signer" != release ]; then
	echo "FAIL: this release is signed with a $signer key; set the EDEL_RELEASE_KEY secret (docs/RELEASE.md)"
	exit 1
fi
# Two releases for each (2026-12-10, Alimardon's choice, to tidy a page
# of 82 files): TAG holds what a person downloads, the disks, the ISO
# (M8.95) and the container image, and the list machines read, release.toml, which is
# out/channel/'s list, naming every update image and add-on by its URL
# under TAG-parts. TAG-parts, a pre-release, holds everything else: the
# update images, the add-ons and their feature files, the package lists,
# bills of materials and VEX, with the list naming them beside it.
parts=$tag-parts
repo=${GITHUB_REPOSITORY:-alimardon123/edel}
people() {
	case "${1##*/}" in *.img.gz | *.qcow2 | *.iso | *.tar.gz) return 0 ;; esac
	return 1
}
rm -rf out/page out/parts
mkdir -p out/page out/parts
for f in out/release/*; do
	if people "$f"; then ln -f "$f" out/page/; else ln -f "$f" out/parts/; fi
done
cp out/channel/release.toml out/page/release.toml
if [ -s out/channel/release.toml.sig ]; then
	cp out/channel/release.toml.sig out/page/release.toml.sig
fi
grep -q "releases/download/$parts/" out/page/release.toml || {
	echo "FAIL: out/channel/release.toml does not name the update images under $parts; ci/build.sh makes it with that release's URL"
	exit 1
}
page_assets=$(cd out/page && ls | tr '\n' ' ')
parts_assets=$(cd out/parts && ls | tr '\n' ' ')
# would WHAT: says what publish does, or would do in a dry run.
would() {
	if [ "$mode" = publish ]; then echo "$*"; else echo "dry run, would $*"; fi
}

# again COMMAND...: tries COMMAND three times. GitHub's servers now and then answer one of the many requests with an
# error (HTTP 500 on 2027-01-02, which left the preview half replaced), so
# each upload is tried three times; --clobber makes a second try safe.
again() {
	for wait in 10 60 0; do
		"$@" && return
		[ "$wait" = 0 ] || { echo "GitHub did not take it; trying again in $wait s"; sleep "$wait"; }
	done
	return 1
}

# upload RELEASE DIR: uploads DIR's files to RELEASE, its signed list
# last, so the list never names a file that is not there yet (a list met
# halfway fails its signature or sha256 check and is refused, never
# installed); then deletes the files an older build left there that DIR
# no longer holds.
upload() {
	to=$1 from=$2
	set --
	for f in "$from"/*; do
		case "$f" in */release.toml | */release.toml.sig) ;; *) set -- "$@" "$f" ;; esac
	done
	again gh release upload "$to" "$@" --clobber
	again gh release upload "$to" "$from/release.toml.sig" "$from/release.toml" --clobber
	gh api "repos/$repo/releases/tags/$to" --jq '.assets[] | "\(.id) \(.name)"' |
		while read -r id name; do
			[ -e "$from/$name" ] || gh api -X DELETE "repos/$repo/releases/assets/$id" >/dev/null
		done
}

# parts_notes TAG: the parts release's notes, pointing people at TAG.
parts_notes() {
	echo "The files Edel OS machines update from: update images and add-ons, with their package lists, bills of materials and security notes. To try or install Edel OS, take the release [$1](https://github.com/$repo/releases/tag/$1)."
}

# The version the preview holds now, or nothing.
preview_version() {
	curl -fsSL https://github.com/alimardon123/edel/releases/download/preview/release.toml 2>/dev/null |
		sed -n 's/^version = "\(.*\)"$/\1/p' || true
}

# newer_than_ours VERSION: whether VERSION is newer than this build's.
newer_than_ours() {
	[ -n "$1" ] && [ "$1" != "$version" ] &&
		[ "$(printf '%s\n%s\n' "$1" "$version" | sort -V | tail -n 1)" = "$1" ]
}

case "$tag" in
preview)
	current=$(preview_version)
	if newer_than_ours "$current"; then
		echo "the preview holds $current, newer than $version; leaving it"
		exit 0
	fi
	would "replace the preview's files (now ${current:-none}) with $version: $page_assets"
	would "replace the files of $parts: $parts_assets"
	if [ "$mode" = publish ]; then
		gh release view "$parts" >/dev/null 2>&1 ||
			gh release create "$parts" --prerelease --title "Edel OS preview: update parts" --notes "$(parts_notes preview)"
		gh release view preview >/dev/null 2>&1 ||
			gh release create preview --prerelease --title "Edel OS preview" --notes-file docs/TRY-IT.md
		gh release edit preview --prerelease --notes-file docs/TRY-IT.md
		# The parts first, as the page's list names them.
		upload "$parts" out/parts
		current=$(preview_version)
		if newer_than_ours "$current"; then
			echo "the preview became $current while uploading, newer than $version; leaving its list"
			exit 0
		fi
		upload preview out/page
	fi
	;;
v*)
	would "make the draft release $tag ($version) with: $page_assets"
	would "make the draft pre-release $parts with: $parts_assets"
	would "leave both and the stable channel alone until the draft is published (release.yml)"
	if [ -e "$checklist/ready" ]; then
		would "attach the preset pictures and defaults.diff and open the issue Release $tag: checklist"
	else
		echo "dry run, would wait for the release checklist (ci/release-checklist.sh gather)"
	fi
	if [ "$mode" = publish ]; then
		gh release create "$parts" --draft --prerelease --title "Edel OS $version: update parts" \
			--notes "$(parts_notes "$tag")" out/parts/*
		gh release create "$tag" --draft --title "Edel OS $version" --notes-file docs/TRY-IT.md out/page/* \
			"$checklist"/pictures/*.png "$checklist"/defaults.diff
		sh ci/release-checklist.sh open "$tag"
	fi
	;;
*)
	echo "FAIL: TAG must be preview or v followed by the version, not $tag"
	exit 2
	;;
esac
