# box.sh, sourced by the spike's host scripts (all.sh, alpine-apps.sh) and by build.sh, hosts.sh and oldest.sh from the repository root, with
# $out set: box BRANCH COMMAND runs COMMAND in a privileged alpine:BRANCH container after apk update
# (BRANCH may name another image, debian:trixie say, which then updates its own package lists),
# with $out at /out, the repository at /src and the spike's scripts at /scripts. EDEL_SPIKE_CA: a CA file the container must
# trust, and then the proxy in $https_proxy is passed on (a cloud session's network); unset in CI.
box() {
	case $1 in *:*) img=$1 ;; *) img=alpine:$1 ;; esac; shift
	case $img in alpine:*) up="apk update -q" ;; debian:*) up="apt-get update -qq" ;; *) up=true ;; esac
	# the proxy takes apt's downloads only over https
	[ -z "${EDEL_SPIKE_CA:-}" ] || case $img in debian:*) up="sed -i s,http:,https:, /etc/apt/sources.list.d/debian.sources && echo 'Acquire::https::CAInfo \"/etc/ssl/certs/ca-certificates.crt\";' >/etc/apt/apt.conf.d/ca && $up" ;; esac
	set -- -v "$out:/out" -v "$PWD/ci/runtime-spike:/scripts:ro" -v "$PWD/ci/alpine-apps:/alpine-apps:ro" -v "$PWD:/src:ro" "$img" sh -c "$up >/dev/null && $*"
	if [ -n "${EDEL_SPIKE_CA:-}" ]; then
		set -- --network host -e https_proxy="$https_proxy" -e http_proxy="$https_proxy" -e no_proxy=127.0.0.1,localhost \
			-v "$EDEL_SPIKE_CA:/etc/ssl/certs/ca-certificates.crt:ro" \
			-v "$EDEL_SPIKE_CA:/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem:ro" "$@"
	fi
	docker run --rm --privileged "$@"
}
