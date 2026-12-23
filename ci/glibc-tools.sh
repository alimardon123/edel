#!/bin/sh
# Which tools downloaded from their makers run on Edel OS (roadmap M10.23):
# the named list below, each as its maker offers it for Linux, given one
# small task with no network, on musl alone and then with the glibc
# add-on's files; and a glibc Python (Miniconda's) with the packages people
# install most. Run by the workflow "Downloaded tools" when these files
# change or someone starts it: it fetches about 2 GB from their makers.
#
#   sh ci/glibc-tools.sh fetch   download and unpack them into out/tools
#   sh ci/glibc-tools.sh compare run them in Alpine's image, without and
#                                with the add-on's packages (out/packages,
#                                ci/packages.sh), with Docker, and write
#                                out/tools/table.md
#   sh ci/glibc-tools.sh inside  run them where this is started, with
#                                out/tools at /tools; a line for each
#
# compare fails when fewer than three in four of the tools that do not run
# on musl alone run with the add-on, the limit M10.23 set for keeping it.
set -eu
dir=$PWD/out/tools

# Calls `tool NAME URL COMMAND` for each. COMMAND runs in the unpacked
# folder and must succeed and print ok as its last line. A URL of `same` is
# the files of the tool NAME starts with, NAME being it and a word more.
tools() {
	npm=https://registry.npmjs.org
	hub=https://github.com
	tool node https://nodejs.org/dist/v26.15.1/node-v26.15.1-linux-x64.tar.xz \
		'bin/node -e "const z = require(\"zlib\"); console.log(z.gunzipSync(z.gzipSync(\"ok\")).toString())"'
	tool deno $hub/denoland/deno/releases/download/v2.9.10/deno-x86_64-unknown-linux-gnu.zip \
		'./deno eval "console.log([\"o\", \"k\"].join(\"\"))"'
	tool bun $npm/@oven/bun-linux-x64/-/bun-linux-x64-1.5.0.tgz 'bin/bun -e "console.log(\"ok\")"'
	tool pnpm $npm/@pnpm/linux-x64/-/linux-x64-10.25.0.tgz './pnpm --version && echo ok'
	tool biome $npm/@biomejs/cli-linux-x64/-/cli-linux-x64-2.6.12.tgz \
		'echo "let  x=1" | ./biome format --stdin-file-path=a.js && echo ok'
	tool esbuild $npm/@esbuild/linux-x64/-/linux-x64-0.28.2.tgz 'echo "let x: number = 1" | bin/esbuild --loader=ts && echo ok'
	tool claude $npm/@anthropic-ai/claude-code-linux-x64/-/claude-code-linux-x64-2.1.356.tgz './claude --version && echo ok'
	tool codex $npm/@openai/codex/-/codex-0.179.0-linux-x64.tgz 'vendor/*/bin/codex --version && echo ok'
	tool uv $hub/astral-sh/uv/releases/download/0.14.0/uv-x86_64-unknown-linux-gnu.tar.gz \
		'd=$PWD; cd "$HOME" && "$d/uv" init --bare --no-python-downloads demo; "$d/uv" --version && echo ok'
	tool ruff $hub/astral-sh/ruff/releases/download/0.17.8/ruff-x86_64-unknown-linux-gnu.tar.gz \
		'echo "x=1" | ./ruff format - && echo ok'
	tool aws https://awscli.amazonaws.com/awscli-exe-linux-x86_64.zip 'dist/aws configure list && echo ok'
	tool terraform https://releases.hashicorp.com/terraform/1.17.3/terraform_1.17.3_linux_amd64.zip \
		'echo "1+1" | ./terraform console && echo ok'
	tool kubectl https://dl.k8s.io/release/v1.38.0/bin/linux/amd64/kubectl './kubectl version --client && echo ok'
	tool gh $hub/cli/cli/releases/download/v2.83.0/gh_2.83.0_linux_amd64.tar.gz 'bin/gh --version && echo ok'
	tool go https://go.dev/dl/go1.27.5.linux-amd64.tar.gz \
		'printf "package main\nfunc main() { println(1) }\n" >"$HOME/a.go" && bin/go run "$HOME/a.go" && echo ok'
	tool rustup https://static.rust-lang.org/rustup/dist/x86_64-unknown-linux-gnu/rustup-init './rustup-init --version && echo ok'
	tool java https://api.adoptium.net/v3/binary/latest/25/ga/linux/x64/jdk/hotspot/normal/eclipse \
		'printf "void main() { IO.println(\"ok\"); }" >"$HOME/A.java" && bin/java "$HOME/A.java"'
	# .NET stops without ICU, a big library for the world's languages, unless
	# it is told to do without: its maker's own advice for small systems.
	tool dotnet https://builds.dotnet.microsoft.com/dotnet/Sdk/10.0.405/dotnet-sdk-10.0.405-linux-x64.tar.gz \
		'./dotnet new list console && echo ok'
	tool dotnet-invariant same \
		'export DOTNET_SYSTEM_GLOBALIZATION_INVARIANT=1; d=$PWD; cd "$(mktemp -d)" && "$d/dotnet" new console && "$d/dotnet" run && echo ok'
	tool julia https://julialang-s3.julialang.org/bin/linux/x64/1.13/julia-1.13.5-linux-x86_64.tar.gz \
		'bin/julia --startup-file=no -e "using LinearAlgebra; det([1.0 2; 3 4]) < 0 && println(\"ok\")"'
	tool hugo $hub/gohugoio/hugo/releases/download/v0.172.2/hugo_extended_0.172.2_linux-amd64.tar.gz \
		'./hugo new site "$HOME/site" && ./hugo -s "$HOME/site" && echo ok'
	tool nvim $hub/neovim/neovim/releases/download/v0.13.0/nvim-linux-x86_64.tar.gz \
		'bin/nvim --headless --clean -c "lua print(vim.json.encode({1}))" -c q && echo && echo ok'
	tool duckdb $hub/duckdb/duckdb/releases/download/v1.5.2/duckdb_cli-linux-amd64.zip \
		'./duckdb -csv -c "select count(*) from range(1000000)" && echo ok'
	tool sqlite3 https://sqlite.org/2026/sqlite-tools-linux-x64-3550000.zip './sqlite3 :memory: "select sqrt(4)" && echo ok'
}
miniconda=https://repo.anaconda.com/miniconda/Miniconda3-py313_26.10.0-0-Linux-x86_64.sh
# The Python packages people install most, and the big ones for data and AI,
# each as the name to install and the name to import.
wheels='numpy:numpy pandas:pandas polars:polars pyarrow:pyarrow duckdb:duckdb scipy:scipy scikit-learn:sklearn
	matplotlib:matplotlib opencv-python-headless:cv2 pillow:PIL cryptography:cryptography pydantic:pydantic lxml:lxml
	torch:torch tensorflow-cpu:tensorflow pondra:pondra'

fail() {
	echo "glibc-tools: FAIL: $*" >&2
	exit 1
}

fetch() {
	mkdir -p "$dir/files"
	tool() { get_tool "$@" & }
	get_tool() {
		if [ "$2" = same ]; then return 0; fi
		if [ -d "$dir/$1" ]; then return 0; fi
		file=$dir/files/$1
		curl -fsSL --retry 3 --connect-timeout 20 -o "$file" "$2" || fail "could not download $1 from $2"
		into=$dir/$1.part
		rm -rf "$into"
		mkdir "$into"
		if tar -xf "$file" -C "$into" 2>/dev/null; then
			:
		elif unzip -q "$file" -d "$into" 2>/dev/null; then
			:
		else
			# A program that comes as itself.
			cp "$file" "$into/${2##*/}"
			chmod +x "$into/${2##*/}"
		fi
		rm "$file"
		# What an archive holds in one folder of its own.
		set -- "$1" "$into"/*
		if [ $# = 2 ] && [ -d "$2" ]; then
			mv "$2" "$dir/$1"
			rm -rf "$into"
		else
			mv "$into" "$dir/$1"
		fi
		echo "$1: $(du -sm "$dir/$1" | cut -f1) MiB"
	}
	tools
	[ -f "$dir/files/miniconda.sh" ] || curl -fsSL --retry 3 -o "$dir/files/miniconda.sh" "$miniconda" || fail "could not download Miniconda"
	wait
	tool() { [ "$2" = same ] || [ -d "$dir/$1" ] || fail "$1 is not there"; }
	tools
	# The wheels its Python takes, picked by pip from what it is told.
	names=$(for w in $wheels; do echo "${w%%:*}"; done)
	version=$(echo "$miniconda" | sed 's/.*-py3\([0-9]*\)_.*/3.\1/')
	set --
	for glibc in 17 27 28 34; do set -- "$@" --platform "manylinux_2_${glibc}_x86_64"; done
	# shellcheck disable=SC2086
	python3 -m pip download -q --only-binary=:all: --python-version "$version" "$@" --platform manylinux2014_x86_64 \
		--extra-index-url https://download.pytorch.org/whl/cpu -d "$dir/files/wheels" $names || fail "pip could not fetch the wheels"
}

inside() {
	HOME=$(mktemp -d)
	export HOME
	tool() {
		said=$(cd "/tools/${1%%-*}" && timeout 120 sh -c "$3" 2>&1) || said="$said
stopped"
		if [ "$(echo "$said" | tail -n 1)" = ok ]; then
			echo "$1|yes|"
		else
			echo "$1|no|$(echo "$said" | grep -v '^stopped$' | grep . | head -n 2 | tr '\n|' ' /' | cut -c1-150)"
		fi
	}
	tools
	if ! said=$(bash /tools/files/miniconda.sh -b -p "$HOME/conda" 2>&1); then
		echo "miniconda|no|$(echo "$said" | tail -n 1 | cut -c1-150 | tr '|' '/')"
		return 0
	fi
	echo "miniconda|yes|"
	for w in $wheels; do
		if said=$("$HOME/conda/bin/python" -m pip install -q --no-index --find-links /tools/files/wheels "${w%%:*}" 2>&1 &&
			timeout 120 "$HOME/conda/bin/python" -c "import ${w##*:}" 2>&1); then
			echo "pip ${w%%:*}|yes|"
		else
			echo "pip ${w%%:*}|no|$(echo "$said" | tail -n 1 | cut -c1-150 | tr '|' '/')"
		fi
	done
}

compare() {
	repo=$PWD/out/packages/packages
	[ -d "$repo" ] || fail "no $repo; run sh ci/packages.sh in the build container first"
	alpine=alpine:$(sed -n 's/^branch = "v\(.*\)"$/\1/p' features/base.toml)
	packages=$(sed -n 's/^packages = \[\(.*\)\]$/\1/p' features/glibc.toml | tr -d '",')
	docker build -q -t edel-tools-musl - <<-EOF || fail "could not make the image without the add-on"
		FROM ${ALPINE:-mirror.gcr.io/library/$alpine}
		RUN apk add -q --no-cache bash
	EOF
	# The add-on's packages and the machine feature's link, as on a machine.
	docker build -q -t edel-tools-glibc -f - "$repo" <<-EOF || fail "could not make the image with the add-on"
		FROM edel-tools-musl
		COPY . /repo
		RUN cp /repo/keys/*.pub /etc/apk/keys/ && apk add -q --no-network --repository /repo $packages && ln -s $(readlink features/machine/lib64) /lib64 && rm -rf /repo
	EOF
	for with in musl glibc; do
		docker run --rm --network none --user 1000 -v "$dir:/tools:ro" -v "$PWD/ci/glibc-tools.sh:/glibc-tools.sh:ro" \
			"edel-tools-$with" sh /glibc-tools.sh inside >"$dir/$with.txt" &
	done
	wait
	table | tee "$dir/table.md"
	awk -F'|' 'NR == FNR { musl[$1] = $2; next } musl[$1] == "no" && $1 !~ /^pip |-/ { need++; if ($2 == "yes") run++ }
		END { print run + 0 " of " need + 0 " tools that do not run on musl alone run with the add-on"; exit !(need > 0 && run * 4 >= need * 3) }' \
		"$dir/musl.txt" "$dir/glibc.txt" || fail "fewer than three in four: drop the add-on (M10.23)"
}

# Both runs beside each other, and what a failure said.
table() {
	echo "| Downloaded | Edel OS alone | With the add-on |"
	echo "|---|---|---|"
	awk -F'|' 'NR == FNR { musl[$1] = $2; next }
		{ print "| " $1 " | " ($1 in musl ? (musl[$1] == "yes" ? "runs" : "no") : "no") " | " ($2 == "yes" ? "runs" : "no: " $3) " |" }' \
		"$dir/musl.txt" "$dir/glibc.txt"
}

case "${1:-}" in
fetch) fetch ;;
compare) compare ;;
inside) inside ;;
*) fail "give fetch, compare or inside" ;;
esac
