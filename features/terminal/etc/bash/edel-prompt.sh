# The prompt of Edel OS's terminals (roadmap M8.117), read by every bash a
# person types in. It tells the terminal where each command starts and
# ends, so that the terminal can show how it went, and it draws a coloured
# bar with the person's name, the folder and the Git branch over the line a
# command is typed on, or a plain line where the bar is switched off
# (terminal.coloured_prompt) or cannot be drawn.
# A prompt of a person's own always stays.
#
# It starts no program at a prompt: everything is read by the shell itself.

# The text console and a serial line have neither the colours nor the marks
# for it.
__edel_console=
case $TERM in linux | dumb | vt[0-9]* | '') __edel_console=1 ;; esac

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

# The bar's next part: its colour as a mark, as a ground, its words' colour
# and its words. The first has a round end before it, the others an arrow of
# the part before.
__edel_part() {
	if [[ -z $__edel_last ]]; then
		text+='\[\e['$__edel_bold$1$'m\]\xEE\x82\xB6\[\e['$2';'$3'm\]'$4
	else
		text+='\[\e['$__edel_last';'$2$'m\]\xEE\x82\xB0\[\e['$3'm\] '$4
	fi
	__edel_last=$1
}

__edel_prompt() {
	local code=$? mark='\[\e]133;A\a\]' end='\[\e]133;B\a\]'
	local sign text= dir name room long before= after=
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
	# The sign to type after. Our terminal turns it green or red once the
	# command after it has ended.
	sign='\[\e[1;34m\]❯\[\e[0m\]'
	# Room between what a command printed and the next one.
	[[ -n $__edel_shapes && -z $__edel_console && -n $__edel_began ]] && printf '\n'
	__edel_began=1
	if [[ -n $__edel_console ]]; then
		text='\u:\w\$ '
	elif [[ -z $__edel_shapes ]]; then
		# From another computer whose this is matters, as everywhere.
		text='\[\e[32m\]\u@\h\[\e[0m\]:\[\e[34m\]\w\[\e[0m\]\$ '
	elif [[ -z $__edel_bar ]]; then
		# As every terminal has it: the name, red for the administrator,
		# the folder, and the branch in brackets.
		((EUID)) && text='\u' || text='\[\e[1;31m\]\u\[\e[0m\]'
		text+=':\w'
		[[ -n $__edel_at ]] && text+=' \[\e[32m\]('${__edel_at//[\\\$\`]/?}')\[\e[0m\]'
		text+=" $sign "
	else
		# The shapes are in the desktop's own monospace font, in any app:
		# round ends, a folder, an arrow and a branch, as bytes, so
		# that no locale changes them.
		PROMPT_DIRTRIM=${PROMPT_DIRTRIM:-3}
		# Where it is wider than the terminal, the person's name goes
		# first, then the way to the folder, then the branch.
		__edel_at=${__edel_at//[\\\$\`]/?}
		name='\u' dir='\w' long='\w' room=$((${COLUMNS:-80} - 12 - ${#__edel_at}))
		long=${long@P} name=${name@P}
		((${#long} + ${#name} + 5 > room)) && name=
		((${#long} > room)) && dir='\W' long='\W' && long=${long@P}
		((${#long} > room)) && __edel_at=
		text= __edel_last=
		[[ -n $name ]] && __edel_part "${__edel_person_colours[@]}" $'\xEF\x80\x87 \\u '
		__edel_part "${__edel_folder_colours[@]}" $'\xEF\x81\xBC '"$dir "
		[[ -n $__edel_at ]] && __edel_part "${__edel_branch_colours[@]}" $'\xEF\x90\x98 '"$__edel_at "
		text+='\[\e[0;'$__edel_last$'m\]\xEE\x82\xB0\[\e[0m\]\n'
		text+=$sign' '
	fi
	[[ -n $__edel_console ]] || text=$before$mark$text$end$after
	PS1=$text
	__edel_ps1=$text
	return "$code"
}

# The bar's colours: the person's name, the folder, the branch and the
# words on them. They are [prompt] of design/tokens.toml, written here by
# EDEL_WRITE_DOCS=1 cargo test -p edel prompt_bar, and the same in every app
# and on light and dark; an app that knows only sixteen colours gets the
# nearest of its own, whose bold black would be a grey.
__edel_rgb=('248;115;21' '228;165;9' '101;167;101' '17;17;27')
case $COLORTERM in
truecolor | 24bit)
	__edel_bold='1;'
	__edel_person_colours=("38;2;${__edel_rgb[0]}" "48;2;${__edel_rgb[0]}" "38;2;${__edel_rgb[3]}")
	__edel_folder_colours=("38;2;${__edel_rgb[1]}" "48;2;${__edel_rgb[1]}" "38;2;${__edel_rgb[3]}")
	__edel_branch_colours=("38;2;${__edel_rgb[2]}" "48;2;${__edel_rgb[2]}" "38;2;${__edel_rgb[3]}")
	;;
*)
	__edel_bold=
	__edel_person_colours=(31 41 30) __edel_folder_colours=(33 43 30)
	__edel_branch_colours=(32 42 30)
	;;
esac

__edel_bar=
__edel_folder=${XDG_CONFIG_HOME:-$HOME/.config}/edel
__edel_ps1=$PS1
# Any other than the system's own prompt is the person's.
case $PS1 in '\h:\w\$ ' | '\s-\v\$ ') __edel_own= ;; *) __edel_own=1 ;; esac
[[ -n $__edel_console ]] || PS0='\e]133;C\a'"$PS0"
PROMPT_COMMAND+=(__edel_prompt)

# One press of Tab lists everything that fits, in ls's colours, where a
# second was needed. A person's own ~/.inputrc says how it is instead.
if [[ $- == *i* && -z $INPUTRC && ! -e $HOME/.inputrc ]]; then
	bind 'set show-all-if-ambiguous on' 'set colored-stats on' 2>/dev/null
fi
