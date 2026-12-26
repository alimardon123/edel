# For scripts and agents

Everything `edel` shows a person, a script, a fleet tool or an AI agent can read too, and see a change before it is made. This page is also on every Edel OS machine, beside the commands and the settings of the version it runs, in the folder `edel --help` names, with an `AGENTS.md` and a skill that tell an agent how to work there.

- **Look:** `--toml`, below.
- **See a change first:** `--plan` on the commands that change much, and `edel settings diff` for settings. [Commands](commands.md) says of each whether it changes anything.
- **Know what happened:** the [exit status](commands.md#exit-statuses), never the words.

## What `--toml` prints

A script, a fleet tool or an agent asks a command for its state with `--toml` and gets TOML on standard output, with nothing else there; warnings go to standard error, and the exit status is one of [the commands page's](commands.md#exit-statuses). The lines a command prints without it are for people: they are translated and may be reworded.

```sh
edel status --toml
```

- The first line is `format = 1`. A later release may add keys, so a reader skips the ones it does not know. A key that goes or changes its meaning raises the number.
- What a machine does not have, or you may not see, is absent, never an empty text.
- Words such as `up-to-date` are fixed and English. Only titles and summaries, which are for people, follow the machine's language or the feature's own words.
- `edel settings get --toml` prints settings in the settings file's own keys, and `edel report` writes a file of its own.

## `edel status --toml`

Everyone sees the keys down to `files.damaged_places`. The rest are there for an administrator (`doas edel status --toml`). On a machine without slots, such as a container, an administrator gets the first part and the command ends with 1.

| Key | Means |
|---|---|
| `version` | The version running |
| `channel` | The channel this machine follows |
| `updates` | `up-to-date`, `available`, `restart-pending` or `not-checked` |
| `available` | The newer version, when `updates` is `available` |
| `checked` | The day of the last check, when `updates` is `up-to-date` |
| `data` | `encrypted`, `not-encrypted` or `no-data-partition` |
| `firewall` | `on`, `off` or `not-in-system` |
| `fixes_until` | The last day this version gets fixes |
| `undone.version` | The update this machine went back from, as it had no network after it |
| `undone.cause` | `update` when the version before has a network, `network-down` when it has none either |
| `slower.since` | The version before, when this one is clearly slower on this machine |
| `slower.item.measure` | `start-seconds`, `memory-mib` or `frame-p99-ms` |
| `slower.item.before` | The version before's median, in the unit `measure` names |
| `slower.item.now` | This version's median |
| `files.checked` | The day the last damage check ended, on a machine with Protect your files |
| `files.damaged` | How many files it left damaged |
| `files.damaged_places` | How many places on the disk it could not heal, older points of the history included |
| `running` | The slot running, `A` or `B` |
| `order` | The slots in the order the next start tries them |
| `no_healthy_slot` | True when no slot had a start left and the machine kept an unhealthy one running |
| `fell_back` | True when the last update did not start and the machine went back |
| `developer_mode` | `off`, `on`, `held`, `on-after-restart`, `off-after-restart` or `reset-at-restart` |
| `effects` | The desktop's effect tier, while a session runs |
| `slot.name` | `A` or `B`; one `[[slot]]` each |
| `slot.ok` | Whether the slot has started well |
| `slot.tries` | The starts counted since it last did |
| `slot.device` | Its partition; absent when this disk has no room for it |
| `slot.version` | The version in it; absent when it is empty |

## `edel update --check --toml`

| Key | Means |
|---|---|
| `running` | The version running |
| `available` | The version the channel or the release named offers |
| `newer` | Whether `edel update` would install it |
| `held` | What `updates.version` holds this machine at, when it holds the release back |
| `released` | When it was released |
| `size` | The bytes it takes in a slot, when the release has this machine's image |

## `edel addon list --toml`

| Key | Means |
|---|---|
| `addon.name` | The name `addons.installed` takes; one `[[addon]]` each |
| `addon.state` | `off`, `chosen`, `pending`, `installed`, `built-in`, `leaving` or `failed` |
| `addon.summary` | What it is, for people |
| `addon.caution` | What to know before it is turned on, when it has such a line |

## `edel platform status --toml`

| Key | Means |
|---|---|
| `level` | The platform level; absent when this system promises none |
| `runtimes` | The Flatpak runtimes apps of the level run on |
| `part.name` | `kernel` or a package; one `[[part]]` each |
| `part.at_least` | The oldest version the level promises |
| `part.version` | The version here; absent when it is not on this system |

## `edel power profile --toml`

| Key | Means |
|---|---|
| `profile.now` | The power profile in use; absent on a computer without them |
| `profile.offered` | The profiles this computer has |
| `processor.hint` | The kernel's name for the processor's hint; absent on a computer without one |
| `processor.now` | Its value |
| `processor.offered` | The values it takes |

## `edel preset list --toml`

| Key | Means |
|---|---|
| `preset.name` | The name `layout.preset` takes; one `[[preset]]` each |
| `preset.title` | Its name for people |
| `preset.built_in` | False for one of your own |
| `preset.in_use` | True for one of them |
| `preset.base` | The built-in preset it lays out from |

## `edel theme list --toml`

| Key | Means |
|---|---|
| `theme.name` | The name `appearance.theme` takes; one `[[theme]]` each |
| `theme.title` | Its name for people |
| `theme.built_in` | False for one of your own |
| `theme.in_use` | True for one of them |

## `edel app find WORDS --toml`

Every match, the best first; `app find WORDS --toml` is the same command.

| Key | Means |
|---|---|
| `app.id` | The app's id, which `edel app install` takes; one `[[app]]` each |
| `app.name` | Its name, in your language |
| `app.version` | Its version, when its page names one |
| `app.summary` | What it does, in your language |
| `app.icon` | The file of its picture, where its catalogue has been fetched |
| `app.sources` | Where it comes from, the one an install takes first: `edel` (our own apps), `flathub`, or the name of a source you added |
| `app.installed` | True when you have it |

## `edel app info NAME --toml`

One app, installed or not.

| Key | Means |
|---|---|
| `id` | The app's id, which `edel app install` takes |
| `name` | Its name, in your language |
| `version` | The version you have, or the one an install gives |
| `newest` | The newest version, when you have another one |
| `summary` | What it does, in your language |
| `sources` | Where it comes from, as in `app.sources` above |
| `installed` | True when you have it |
| `licence` | Its licence, as its maker names it, such as `MPL-2.0` |
| `website` | Its maker's page for it |
| `download` | What it downloads at most, such as `132.6 MB`, without the libraries it shares with other apps |
| `on_disk` | What it then takes on the disk, counted the same way |
| `may_reach` | What it may reach beyond its own files and those you open in it, in your language; absent when it could not be read |

## `edel app list --toml`

| Key | Means |
|---|---|
| `app.id` | The app's id; one `[[app]]` each |
| `app.name` | Its name, in your language |
| `app.version` | The version you have, when it names one |
| `app.source` | Where it came from, as in `app.sources` above |
| `app.default` | True for the default apps, which come with the system |
| `app.held` | True when it stays on this version since its update was undone |
| `app.in_settings` | True when `apps.installed` names it, so each administrator gets it |

## `edel web-app list --toml`

| Key | Means |
|---|---|
| `web_app.id` | The app's id, as the launcher and its files have it; one `[[web_app]]` each |
| `web_app.name` | The name `edel web-app remove` takes |
| `web_app.url` | Its website |
