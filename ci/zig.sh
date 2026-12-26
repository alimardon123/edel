#!/bin/sh
# Prints the path of the Zig that builds the terminal's engine (M8.117), for
# machines whose packages have none: Ubuntu's archive holds no Zig, Alpine's
# does. The maker's own build comes as a Python package from PyPI, checked
# against the sum below, and stays in ~/.cache/edel-zig, which CI keeps
# between runs.
#
#   export ZIG=$(sh ci/zig.sh)
set -eu

# The version the engine asks for, and its package's sum: written here only.
version=0.17.1
sum=ea6cc5d87b033cf0aedfbc8f9549a908cae6c50ac31f1698188fa48a74524b54

case "$(zig version 2>/dev/null || true)" in
"${version%.*}".*)
	command -v zig
	exit 0
	;;
esac
dir=$HOME/.cache/edel-zig/$version
if [ ! -x "$dir/ziglang/zig" ]; then
	[ "$(uname -m)" = x86_64 ] || {
		echo "zig.sh: this only knows Zig's build for x86_64; install Zig ${version%.*} and put it on PATH" >&2
		exit 1
	}
	rm -rf "$dir"
	mkdir -p "$dir"
	new=$(mktemp -d)
	trap 'rm -rf "$new"' EXIT
	echo "ziglang==$version --hash=sha256:$sum" >"$new/wanted"
	python3 -I -m pip download --quiet --no-deps --only-binary :all: --require-hashes -r "$new/wanted" -d "$new" >&2
	python3 -I -m zipfile -e "$new"/ziglang-*.whl "$dir"
	chmod +x "$dir/ziglang/zig"
fi
echo "$dir/ziglang/zig"
