# Coming from Ubuntu or RHEL

Edel OS does the same jobs with fewer, different tools. Its system is read-only and updates as a whole, so most habits move from changing the system to choosing what runs on top of it ([How Edel OS works](how-it-works.md)).

| You used to | On Edel OS |
|---|---|
| `systemctl start NAME`, `stop`, `status` | `rc-service NAME start`, `stop`, `status` (OpenRC) |
| `systemctl enable NAME` | `edel settings set services.FEATURE=true` for a switchable feature such as `ssh`, or Settings; the settings file keeps it ([the settings file](../settings.md)) |
| `journalctl` | the system log, `/var/log/messages`; the desktop's own log is `~/.local/state/edel/session.log`; `edel report` gathers both ([Messages and logs](../MESSAGES.md)) |
| `apt install NAME` or `dnf install NAME` an app, `search`, `remove`, `list --installed`, `upgrade` | `app install NAME`, `app find WORDS`, `app remove NAME`, `app list`, `app update` ([Commands](commands.md)): apps come from our own store or Flathub, and an administrator's go to every administrator and into the settings file |
| `apt install` a terminal tool, such as `fastfetch`, `htop`, `git` or `vim` | the same `app install NAME`: about 4,900 of Alpine's tools, each installed in a second or two for you alone, with no password ([Terminal tools](#terminal-tools)). Typing a command that is not there names the line that installs it |
| `apt install` a server | an OCI container with Podman (the `containers` add-on, or the Developer profile) |
| `apt install` build tools | a dev container, so each project has its own tools and the system stays clean |
| a command-line tool downloaded from its maker, `pip` packages | the `glibc` add-on, and it runs from the terminal as it is; for `pip`, a downloaded Python such as Miniconda's |
| a vendor's `.deb` or `.rpm`, an AppImage, Homebrew | the dev box (the `containers` add-on), a small Ubuntu LTS inside Edel OS on your own home folder: `apt install NAME` or `apt install ./FILE.deb` in any terminal, without `doas`, makes it the first time and installs there, and `pip install` works too; what you installed is then in the launcher and runs from any terminal. Dev box in the launcher opens a terminal in it, for the rest |
| `apt upgrade`, `dnf upgrade` | `edel update`, which installs the next release beside this one; `edel rollback` goes back |
| `/etc` files by hand | one settings file, `edel settings set`, `diff`, `export` and `apply`; a file copies a machine to another |
| `sudo` | `doas`; an administrator runs `edel` through it with no password, and `edel` asks for one before a change that could break or open the machine (an install, an update) |
| `ufw` or `firewalld` | the `firewall` feature: on where there is a screen, off without one; `services.firewall = true` or `false` sets it either way |
| a PPA, a changed kernel, your own packages | developer mode (`system.developer_mode`), which keeps the system's own parts yours to change and undoes them with one reset |

## Terminal tools

`app install NAME` finds windowed apps and terminal tools alike. When an app and a tool have the same name, it asks which you mean; `tool:NAME` always means the tool. A tool lies in your own home, so another person of the computer installs their own, and it changes nothing of the system. A few things follow from that:

- A tool runs with your rights and never more: `doas` does not work from inside one, so in a shell or `tmux` that you installed as a tool, open a new terminal window for `doas` and for `edel` commands that change the system.
- A tool that needs root to be of use, or a service that runs in the background, is not for `app`: take an add-on, a container or the dev box.
- What a tool would put into `/etc` for the whole system lies in its own folder and is not read; your own settings of it, in your home, are.
- `app update` updates them, and brings them along after Edel OS moved to a new yearly release. A tool that is running keeps its version until you start it again.
- In [developer mode](developer-mode.md) they do not run, as `apk add` installs the same packages into the system there.

Everything Settings does, `edel` does too, with the same names: `edel settings` lists the pages, and `edel settings get KEY` says where a value comes from.
