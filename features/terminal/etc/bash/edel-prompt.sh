# The prompt of Edel OS's terminals (roadmap M8.117), read by every bash a
# person types in. It tells the terminal where each command starts and
# ends, so that the terminal can show how it went, and it draws a coloured
# bar with the folder, the Git branch and the time, or a plain line where
# the bar is switched off (terminal.coloured_prompt) or cannot be drawn.
# A prompt of a person's own always stays.
#
# It starts no program at a prompt: everything is read by the shell itself.

# The text console has neither the colours nor the marks for it.
__edel_console=
case $TERM in linux | dumb | '') __edel_console=1 ;; esac

# Whether the bar can be drawn here. Its shapes come from this computer's
# fonts, which a person signed in from another one does not have, and a
# shell that counts bytes would count them wrong.
__edel_shapes=$'\xE2\x9D\xAF'
((${#__edel_shapes} == 1)) && [[ -z $SSH_CONNECTION ]] || __edel_shapes=

# The branch of the folder, from Git's own file; nothing outside Git.
__edel_branch() {
	local dir=$PWD head
	__edel_at=
	while :; do
		if [[ -e $dir/.git ]]; then
			head=$dir/.git/HEAD
			# In a worktree .git is a file that names the folder.
			if [[ -f $dir/.git ]]; then
				read -r _ head <"$dir/.git" || return
				[[ $head == /* ]] || head=$dir/$head
				head=$head/HEAD
			fi
			[[ -r $head ]] && read -r head <"$head" || return
			case $head in
			'ref: '*) __edel_at=${head#ref: refs/heads/} ;;
			*) __edel_at=${head:0:7} ;;
			esac
			return
		fi
		[[ -n $dir && $dir != / ]] || return
		dir=${dir%/*}
	done
}

# Whether the bar is wanted: asked again only when what is in the
# person's settings folder is not what it was.
__edel_wanted() {
	[[ -n $__edel_shapes ]] || return
	local file now='='
	local -a lines
	for file in "$__edel_folder"/*.toml; do
		[[ -r $file ]] && mapfile -t lines <"$file" && now+=${lines[*]}
	done
	[[ $__edel_was == "$now" ]] && return
	__edel_was=$now
	__edel_bar=1
	[[ $(edel settings get terminal.coloured_prompt 2>/dev/null) == *false* ]] && __edel_bar=
	return 0
}

__edel_prompt() {
	local code=$? mark='\[\e]133;A\a\]' end='\[\e]133;B\a\]'
	local text dir now=1 room long before= after=
	# A code editor wraps the prompt in marks of its own, afresh each time.
	[[ -n $__vsc_custom_PS1 && $PS1 == "$__vsc_custom_PS1" ]] && PS1=$__vsc_original_PS1
	# One the person set after this one stays as it is; what a tool wrote
	# beside this one, as Python's environments do, stays beside it.
	if [[ $PS1 == *"$mark"*"$end"* ]]; then
		before=${PS1%%"$mark"*} after=${PS1##*"$end"}
	elif [[ $PS1 != "$__edel_ps1" ]]; then
		__edel_own=1
	fi
	if [[ -z $__edel_console ]]; then
		printf '\e]133;D;%s\a' "$code"
	fi
	if [[ -n $__edel_own ]]; then
		[[ -n $__edel_console || $PS1 == *'133;A'* ]] || PS1=$mark$PS1$end
		__edel_ps1=$PS1
		return "$code"
	fi
	__edel_wanted
	__edel_branch
	# Room between what a command printed and the next bar.
	[[ -n $__edel_bar && -n $__edel_began ]] && printf '\n'
	__edel_began=1
	if [[ -n $__edel_console ]]; then
		text='\u:\w\$ '
	elif [[ -z $__edel_bar ]]; then
		text='\[\e[1;32m\]\u\[\e[0m\]:\[\e[1;34m\]\w\[\e[0m\]\$ '
	else
		# Each part is a colour of the terminal's own sixteen, turned
		# around, so the words on it are the terminal's background and the
		# bar follows its colours, light or dark, in every app. The shapes are
		# in the desktop's own monospace font, in any app: round
		# ends, a folder, an arrow, a branch and a clock, as bytes, so that
		# no locale changes them.
		PROMPT_DIRTRIM=${PROMPT_DIRTRIM:-3}
		# Where it would take over two thirds of the line, the time goes
		# first, then the way to the folder, then the branch.
		__edel_at=${__edel_at//[\\\$\`]/?}
		dir='\w' long='\w' room=$((${COLUMNS:-80} * 2 / 3 - 8 - ${#__edel_at}))
		[[ -n $__edel_at ]] && ((room -= 5))
		long=${long@P}
		((${#long} + 9 > room)) && now=
		((${#long} > room)) && dir='\W' long='\W' && long=${long@P}
		((${#long} > room)) && __edel_at=
		text=$'\[\e[34m\]\xEE\x82\xB6\[\e[7m\]\xEF\x81\xBC '"$dir "
		if [[ -n $__edel_at ]]; then
			text+=$'\[\e[27;45m\]\xEE\x82\xB0\[\e[7;35;49m\] \xEF\x90\x98 '"$__edel_at "
		fi
		if [[ -n $now ]]; then
			text+=$'\[\e[27;46m\]\xEE\x82\xB0\[\e[7;36;49m\] \xEF\x80\x97 \A '
		fi
		text+=$'\[\e[27m\]\xEE\x82\xB4\[\e[0m\] '
		((code)) && text+='\[\e[1;31m\]❯\[\e[0m\] ' || text+='\[\e[1;35m\]❯\[\e[0m\] '
	fi
	[[ -n $__edel_console ]] || text=$before$mark$text$end$after
	PS1=$text
	__edel_ps1=$text
	return "$code"
}

__edel_bar=
__edel_folder=${XDG_CONFIG_HOME:-$HOME/.config}/edel
__edel_ps1=$PS1
# Any other than the system's own prompt is the person's.
case $PS1 in '\h:\w\$ ' | '\s-\v\$ ') __edel_own= ;; *) __edel_own=1 ;; esac
[[ -n $__edel_console ]] || PS0='\e]133;C\a'"$PS0"
PROMPT_COMMAND+=(__edel_prompt)
