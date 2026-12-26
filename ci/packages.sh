#!/bin/sh
# Builds our own Alpine packages, each packages/NAME/APKBUILD, with abuild
# into the apk repository out/packages/packages, signed with a throwaway key
# made here, whose public half goes into the repository's keys/ folder.
# `edel image build --repository out/packages/packages` then takes these
# packages before Alpine's, and the image keeps neither the repository nor
# the key (ci/build.sh passes it to every image). A package is here only
# while Alpine's own needs a fix it does not ship yet, or, as the terminal's
# font (M8.117), Alpine has none like it; each APKBUILD says why and when it
# goes.
#
# Runs inside the build container as root, before the images:
#
#   sh ci/packages.sh
#
# Beside them go the packages of Ubuntu's that the glibc add-on is made of,
# repacked by ci/ubuntu.sh from packages/ubuntu (M10.23).
#
# When packages/, features/base.toml, the two scripts and Ubuntu's newest versions are
# unchanged since the last build (their hash in out/packages/stamp, kept by
# CI's cache), nothing is built again.
set -eu
out=$PWD/out/packages
repo=$out/packages
# Where abuild keeps the sources it downloads; SRCDEST names another
# folder, for a local run that has them already.
sources=${SRCDEST:-$out/src}

if ! ls packages/*/APKBUILD >/dev/null 2>&1; then
	rm -rf "$out"
	echo "packages: none of our own"
	exit 0
fi

# The Alpine branch too: a new branch builds them again against it. And
# Ubuntu's versions of today, so a security update is in the next build.
# ci/alpine-apps/build.sh runs this in a folder with packages of its own and
# none of Ubuntu's.
scripts= ubuntu=
if [ -d packages/ubuntu ]; then
	scripts="ci/packages.sh ci/ubuntu.sh"
	ubuntu=$(sh ci/ubuntu.sh newest)
fi
# shellcheck disable=SC2086
stamp=$({ find packages features/base.toml $scripts -type f | LC_ALL=C sort | xargs sha256sum; echo "$ubuntu"; } | sha256sum | cut -d' ' -f1)
if [ -f "$out/stamp" ] && [ "$(cat "$out/stamp")" = "$stamp" ] && ls "$repo"/keys/*.pub >/dev/null 2>&1; then
	echo "packages: unchanged since the last build, kept: $(ls "$repo"/*/*.apk | wc -l) packages"
	exit 0
fi
rm -rf "$out"
mkdir -p "$repo/keys"

tries=0
until apk add --no-cache abuild build-base openssl; do
	tries=$((tries + 1))
	[ "$tries" -lt 3 ] || exit 1
	echo "packages: installing abuild failed, try $tries of 3; trying again in 10 s"
	sleep 10
done

# A new key every time the packages change: it signs only this repository,
# which never leaves the build.
# abuild names the key it signs with in PACKAGER_PRIVKEY and looks for
# the public half beside it.
export PACKAGER="Edel OS CI <ci@edel.invalid>"
export PACKAGER_PRIVKEY="$out/keys/edel-ci.rsa"
mkdir -p "$out/keys"
openssl genrsa -out "$PACKAGER_PRIVKEY" 4096 2>/dev/null
openssl rsa -in "$PACKAGER_PRIVKEY" -pubout -out "$PACKAGER_PRIVKEY.pub" 2>/dev/null
cp "$PACKAGER_PRIVKEY.pub" "$repo/keys/"
# apk index checks each package's signature against the host's keys, so
# the key stays there only while the packages build: edel image build
# copies the host's keys into every image.
cp "$PACKAGER_PRIVKEY.pub" /etc/apk/keys/
trap 'rm -f /etc/apk/keys/edel-ci.rsa.pub' EXIT

# eudev's own tests (its check) mount empty folders over the rules
# folders, which the build container lacks without eudev installed.
mkdir -p /etc/udev/rules.d /lib/udev/rules.d

for apkbuild in packages/*/APKBUILD; do
	dir=$(dirname "$apkbuild")
	began=$(date +%s)
	# -F: the container runs as root; -r: install what the build needs.
	(cd "$dir" && REPODEST=$out SRCDEST=$sources abuild -F -r)
	echo "packages: $(basename "$dir") took $(($(date +%s) - began)) s"
done
if [ -n "$ubuntu" ]; then
	echo "$ubuntu" | sh ci/ubuntu.sh repack "$repo/x86_64" "$PACKAGER_PRIVKEY"
	# abuild's index again, now with these too. All are in this one folder, the
	# noarch ones as well, so the index says so.
	# shellcheck disable=SC2016
	apk mkndx --quiet --pkgname-spec 'x86_64/${name}-${version}.apk' --sign-key "$PACKAGER_PRIVKEY" --output "$repo/x86_64/APKINDEX.tar.gz" "$repo"/x86_64/*.apk
fi
rm -rf "$out/src" "$out/keys"
echo "$stamp" >"$out/stamp"
echo "packages: built $(ls "$repo"/*/*.apk | wc -l) packages into $repo"
