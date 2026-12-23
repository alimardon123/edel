#!/bin/sh
# Repacks the few packages of Ubuntu's archive that packages/ubuntu/
# packages.list names as packages for apk, for the glibc add-on (M10.23).
# Runs inside the Alpine build container as root:
#
#   sh ci/ubuntu.sh newest          prints each package as the archive has
#                                   it now: our name, our version, Ubuntu's
#                                   version, source, path, sha256, licence
#   sh ci/ubuntu.sh repack DIR KEY  fetches and repacks them into DIR,
#                                   signed with KEY; reads newest's lines
#                                   on standard input
#
# The chain of trust is apt's: the release file's signature is checked
# with Ubuntu's archive keys (packages/ubuntu/archive.gpg), it names the
# index's sha256, and the index each package's. Like Alpine's packages,
# each build takes the newest: the release's own or, once there is one,
# its security update. ci/bom.sh tells when an image has fallen behind.
#
# A package gets its libraries and its copyright file, nothing else, and
# keeps Ubuntu's folder for them, which no musl program looks in.
set -eu
from=packages/ubuntu
mirror=https://archive.ubuntu.com/ubuntu
arch=amd64
libs=usr/lib/x86_64-linux-gnu

die() {
	echo "ubuntu: FAIL: $*" >&2
	exit 1
}

# get URL FILE: in up to three tries.
get() {
	tries=0
	until wget -q -T 30 -O "$2" "$1"; do
		tries=$((tries + 1))
		[ "$tries" -lt 3 ] || die "could not fetch $1"
		sleep 5
	done
}

# is FILE SHA256
is() {
	[ "$(sha256sum <"$1" | cut -d' ' -f1)" = "$2" ] || die "$1 is not the file Ubuntu signed"
}

# tools NAME...: Alpine's packages this step needs.
tools() {
	apk add --quiet --no-cache "$@" >&2 || die "could not install $*"
}

newest() {
	suite=$(sed -n 's/^suite //p' "$from/packages.list")
	[ -n "$suite" ] || die "$from/packages.list names no suite"
	# The release first, its security updates after it, so the last line of
	# a package below is the newest.
	for pocket in "$suite" "$suite-security"; do
		get "$mirror/dists/$pocket/InRelease" "$tmp/InRelease"
		gpgv -q --keyring "$PWD/$from/archive.gpg" --output - "$tmp/InRelease" >"$tmp/Release" 2>"$tmp/gpgv" ||
			die "the signature of $pocket is not Ubuntu's: $(cat "$tmp/gpgv")"
		grep -qx "Suite: $pocket" "$tmp/Release" || die "the signed release file is not $pocket's"
		sum=$(awk -v f="main/binary-$arch/Packages.xz" '/^SHA256:/ { s = 1; next } /^[^ ]/ { s = 0 } s && $3 == f { print $1 }' "$tmp/Release")
		[ -n "$sum" ] || die "$pocket's release file names no package index"
		get "$mirror/dists/$pocket/main/binary-$arch/by-hash/SHA256/$sum" "$tmp/Packages.xz"
		is "$tmp/Packages.xz" "$sum"
		xz -dc "$tmp/Packages.xz" | awk '
			/^Package: / { name = $2; source = $2 }
			/^Source: / { source = $2 }
			/^Version: / { version = $2 }
			/^Filename: / { path = $2 }
			/^SHA256: / { sum = $2 }
			/^$/ { print name, version, source, path, sum }'
	done >"$tmp/all"
	sed -n 's/^deb //p' "$from/packages.list" >"$tmp/wanted"
	awk '
		NR == FNR { found[$1] = $2 " " $3 " " $4 " " $5; next }
		!($1 in found) { print "ubuntu: FAIL: the archive has no " $1 > "/dev/stderr"; exit 1 }
		{
			split(found[$1], f, " ")
			# apk wants numbers and dots: 1:4.5.1-1ubuntu2 is 4.5.1.1.2.
			ours = f[1]
			sub(/^[0-9]+:/, "", ours)
			gsub(/[^0-9]+/, ".", ours)
			gsub(/^\.|\.$/, "", ours)
			licence = $0
			sub(/^[^ ]+ /, "", licence)
			print "ubuntu-" $1, ours "-r0", f[1], f[2], f[3], f[4], licence
		}' "$tmp/all" "$tmp/wanted"
}

repack() {
	while read -r name version theirs source path sum licence; do
		root=$tmp/$name
		mkdir -p "$root" "$tmp/deb"
		get "$mirror/$path" "$tmp/deb/file.deb"
		is "$tmp/deb/file.deb" "$sum"
		(cd "$tmp/deb" && ar x file.deb)
		set -- "$tmp"/deb/data.tar.*
		case $1 in
		*.zst) zstd -dcq "$1" ;;
		*.xz) xz -dc "$1" ;;
		*) die "$path holds $(basename "$1"), which this script does not open" ;;
		esac | tar -x -C "$tmp/deb"
		mkdir -p "$root/$libs" "$root/usr/share/licenses/$name"
		cp -a "$tmp/deb/$libs"/*.so.* "$root/$libs/"
		page=https://launchpad.net/ubuntu/+source/$source/$theirs
		doc=$tmp/deb/usr/share/doc/${name#ubuntu-}/copyright
		if [ -f "$doc" ]; then
			cp "$doc" "$root/usr/share/licenses/$name/"
		else
			# GCC's libraries keep theirs in a package of its own.
			echo "$licence; the source is at $page" >"$root/usr/share/licenses/$name/copyright"
		fi
		chown -R 0:0 "$root"
		apk mkpkg --files "$root" --output "$out/$name-$version.apk" --sign-key "$key" \
			--info "name:$name" --info "version:$version" --info arch:x86_64 \
			--info "description:Ubuntu's ${name#ubuntu-} $theirs, repacked for programs that need glibc" \
			--info "url:$page" \
			--info "origin:ubuntu-$source" --info "license:$licence" >&2
		rm -rf "$tmp/deb"
		echo "ubuntu: $name $theirs, $(du -sk "$root" | cut -f1) KiB"
	done
}

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
case "${1:-}" in
newest)
	tools gpgv xz
	newest
	;;
repack)
	out=$2
	key=$3
	tools binutils tar xz zstd
	repack
	;;
*) die "give newest, or repack DIR KEY" ;;
esac
