# box.sh, sourced by the spike's host scripts (all.sh, alpine-apps.sh) from the repository root, with
# $out set: box BRANCH COMMAND runs COMMAND in a privileged alpine:BRANCH container after apk update,
# with $out at /out and the spike's scripts at /scripts. EDEL_SPIKE_CA: a CA file the container must
# trust, and then the proxy in $https_proxy is passed on (a cloud session's network); unset in CI.
box() {
	img=alpine:$1; shift
	set -- -v "$out:/out" -v "$PWD/ci/runtime-spike:/scripts:ro" "$img" sh -c "apk update -q >/dev/null && $*"
	if [ -n "${EDEL_SPIKE_CA:-}" ]; then
		set -- --network host -e https_proxy="$https_proxy" -e http_proxy="$https_proxy" \
			-v "$EDEL_SPIKE_CA:/etc/ssl/certs/ca-certificates.crt:ro" "$@"
	fi
	docker run --rm --privileged "$@"
}
