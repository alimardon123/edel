# shellcheck shell=bash
# The hint for a command that is not there (M8.108): bash calls this
# function instead of failing alone, and `edel app not-found` says what to
# do, the package that brings the command or where to look for one.
command_not_found_handle() {
	/usr/bin/edel app not-found "$1"
	return 127
}
