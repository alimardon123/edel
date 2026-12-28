#!/bin/sh
# Plays our files app's clouds (M10.36) with the real rclone and a real
# keyring: a cloud is added, opened, filled and closed, and its program is
# killed in the middle. A folder stands in for the cloud and a small script
# for the sign-in page, the one part that needs somebody's account. For
# running by hand on a computer with rclone, dbus and gnome-keyring:
#   sh ci/cloud-test.sh
set -eu

RCLONE=$(command -v "${RCLONE:-rclone}")
work=$(mktemp -d)
end() {
	for at in "$work"/run/edel-clouds/*; do
		[ ! -d "$at" ] || fusermount3 -uzq "$at" || true
	done
	rm -rf "$work"
}
trap end EXIT
mkdir -p "$work/bin" "$work/store" "$work/home" "$work/state"
mkdir -m 700 "$work/run"
cat >"$work/bin/rclone" <<EOF
#!/bin/sh
case " \$* " in
*" reconnect "*)
	echo 'NOTICE: go to the following link: http://127.0.0.1:53682/auth?state=x' >&2
	exec "$RCLONE" "\$1" "\$2" "\$3" config create cloud alias "remote=$work/store" --no-output
	;;
esac
exec "$RCLONE" "\$@"
EOF
chmod +x "$work/bin/rclone"

# Built with the usual home, tried with one that is thrown away.
cargo test --locked -p edel-files --no-run
export PATH="$work/bin:$PATH" EDEL_TEST_STORE="$work/store"
export XDG_RUNTIME_DIR="$work/run" XDG_STATE_HOME="$work/state"
export XDG_DATA_HOME="$work/home"
# shellcheck disable=SC2016 # the inner shell reads $PATH and the rest
dbus-run-session -- sh -c '
	printf x | gnome-keyring-daemon --unlock --components=secrets >/dev/null
	cargo test --locked -p edel-files -- --ignored a_cloud_is
'
