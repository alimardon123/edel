#!/bin/sh
# sign.sh REPO KEYFILE [keep] (M10.12), in an alpine container after apps.sh: signs every commit of the
# Flatpak repository REPO and its summary with the private key KEYFILE (ASCII armoured, no
# passphrase), as Flatpak checks them, and writes its public key beside the repository, REPO.gpg,
# for a machine's remote. With no KEYFILE (a pull request, or before Alimardon makes the real key)
# it makes a throwaway key, for this run only. Keeps each
# ref's build and the one before it, or with `keep` everything, for hold.sh to go back to.
set -eu
repo=$1 key=${2:-}
apk add -q gnupg flatpak ostree >/dev/null
export GNUPGHOME=/tmp/gnupg; rm -rf $GNUPGHOME; mkdir -m 700 $GNUPGHOME
if [ -n "$key" ] && [ -s "$key" ]; then gpg -q --batch --import "$key"; kind=release
else
	gpg -q --batch --passphrase '' --quick-gen-key 'Edel OS apps (throwaway) <apps@edel.invalid>' ed25519 sign 1d
	kind=throwaway
fi
id=$(gpg --list-secret-keys --with-colons | sed -n 's/^fpr:*\([0-9A-F]*\):.*/\1/p' | head -1)
# a ref fetched from the published repository and not rebuilt is signed already, as is each build before;
# an archive's commits name a build before that is not in it (archive.sh), so it is looked for, not only named
for ref in $(for x in $(ostree --repo=$repo refs); do echo $x; ! ostree --repo=$repo show $x^ >/dev/null 2>&1 || echo $x^; done); do
	ostree --repo=$repo gpg-sign --gpg-homedir=$GNUPGHOME $ref $id 2>/tmp/sign.err || grep -qi 'already signed' /tmp/sign.err || { cat /tmp/sign.err; exit 1; }
done
# each ref keeps its build and the one before (for undo, M7.20), and nothing older
prune='--prune --prune-depth=1'; [ "${3:-}" != keep ] || prune=
flatpak build-update-repo $prune --gpg-sign=$id --gpg-homedir=$GNUPGHOME $repo >/dev/null
gpg --export $id >$repo.gpg
echo "SIGNED key=$kind fingerprint=$id refs=$(ostree --repo=$repo refs | wc -l)"
