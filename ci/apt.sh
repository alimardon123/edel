#!/bin/sh
# Installs Ubuntu packages on a GitHub runner from the packages an earlier
# run of the same job kept with actions/cache in ~/.cache/edel-apt, so only
# what changed since is downloaded. Ubuntu's mirror for the runners
# sometimes gave 36 kB/s, and QEMU's 45 MB then took 20 minutes in one job
# of a run: 12 of 93 installs took over 5 minutes (October 2026).
# Usage: sh ci/apt.sh PACKAGE...
set -eu
dir=$HOME/.cache/edel-apt
sudo mkdir -p "$dir/partial"
# The runner image of 2026-12-07 (Ubuntu 26.04, 20261207.23) came with
# only Microsoft's repository in its sources, so every package of Ubuntu's
# own was "Unable to locate". Ubuntu's archive is added back when no
# source names it, from the mirror the runners use.
if ! grep -rqs 'ubuntu\.com/ubuntu' /etc/apt/sources.list /etc/apt/sources.list.d/; then
	codename=$(. /etc/os-release && echo "$VERSION_CODENAME")
	printf '%s\n' "Types: deb" "URIs: http://azure.archive.ubuntu.com/ubuntu/" \
		"Suites: $codename $codename-updates $codename-backports" "Components: main universe restricted multiverse" \
		"Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg" "" \
		"Types: deb" "URIs: http://security.ubuntu.com/ubuntu/" "Suites: $codename-security" \
		"Components: main universe restricted multiverse" "Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg" |
		sudo tee /etc/apt/sources.list.d/edel-ubuntu.sources >/dev/null
	echo "apt: the runner had no source for Ubuntu's archive; added $codename's"
fi
# Microsoft's repository, which the runner images carry, answered 403 and
# was "no longer signed" on 2026-12-12, failing apt-get update; nothing is
# installed from it, so its sources are left out.
for list in $(grep -rls 'packages\.microsoft\.com' /etc/apt/sources.list.d/ 2>/dev/null); do
	sudo mv "$list" "$list.disabled"
	echo "apt: left out Microsoft's repository ($list)"
done
sudo apt-get update
sudo apt-get install -y -o Dir::Cache::archives="$dir" "$@"
# actions/cache packs the folder as the runner's user.
sudo rm -rf "$dir/partial" "$dir/lock"
sudo chown -R "$(id -u):$(id -g)" "$dir"
