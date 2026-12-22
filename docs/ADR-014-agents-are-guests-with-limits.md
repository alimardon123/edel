# ADR-014: AI agents are guests with limits

**Status:** Proposed
**Date:** 2026-12-20, amended 2026-12-20 (action items 2 and 5: the skill file, the tested list and the hot key portal; action item 6: apps an agent makes), amended 2026-12-22 (rule 5: no AI maker is favoured)
**Deciders:** Alimardon
**Related:** ADR-007 (customization levels; add-ons), ADR-008 (every setting the same in Settings, `edel settings` and the settings file), ADR-006 (the settings file never holds secrets), ADR-009 (no fleet agent, no telemetry), ADR-010 (seams of files and standard protocols, no plugin API), ADR-013 (files' history), M7.9 (the AI agents add-on), M8.89 (agents get only the files and keys the person allows), [design principles](DESIGN-PRINCIPLES.md), [roadmap](ROADMAP.md)

## Context

An AI agent is a program whose behaviour is steered by the text it reads. A web page or a mail with hidden instructions can turn it against the person it works for. Operating systems were built for programs that do what their user meant, so most of them give an agent everything its user has.

Edel OS did the same. M7.9, built in October 2026, says an agent "acts as the person who runs it". The review of 2026-12-19 against an ideal system rated this our weakest area and called it "the thing to avoid: an agent steered by a web page it read has all of the person's files, keys and network". M8.89 now plans the limits.

On 2026-12-19 Alimardon asked "how we can prepare our operating system future-proof for this AI and agentic era", and whether Edel OS could "become a fundamental block to support this ai and agents". Their standing rules: AI features are the person's choice and modular, an add-on costs nothing against a built-in part, and Edel OS is never called "AI-free". On 2026-12-20 they gave the go to write the rules below as one decision and to plan the first steps. Later that day, after a look at what the AI labs ship (their desktop apps for Linux come as Ubuntu, Debian and Fedora packages, and the labs, Windows and Android are settling on open formats for tools and skills), they chose to plan three additions: a skill file on the machine, apps' hot keys through the standard portal, and a tested list of the agents people bring.

What we found when we looked (2026-12-19, from the web, second-hand for the most part): Windows gives agents an identity and a desktop of their own; the systems that bolt an assistant into the desktop are marked down for needing an account, for having no off switch and for memory held; the parts reviewers praise are the sandboxes; models and agent apps change every few months. What an agent needs from the system under it changes slowly: limits, a record, undo, and a system it can read.

## Decision

Edel OS does not become an "AI operating system". It is the computer on which an agent is safest to run and easiest to check. Five rules bind every step, add-on and app of ours from here on.

### 1. The system never needs a model

Starting, updating, falling back, recovering, Settings, the installer and every security decision are ordinary code that tests can hold. No model, local or remote, sits on any of those paths. AI is something a person adds, as an add-on or an app (ADR-007 level 2, Flatpak, a container), on top of a system that is complete without it. No assistant, model or agent service is in the base or runs unasked.

### 2. An agent is never the person

An agent runs with only the folders, keys and network the person gave it, each a line of the settings file with the same name in Settings and `edel settings` (ADR-008), and never with the person's whole home, their SSH or keyring items, or their password. M8.89 builds this for the add-on's agents. Until it lands, the add-on says in plain words what an agent can reach today (M8.92), because M7.9's agents still act as the person.

### 3. What an agent changes is shown and can be undone

Settings change only as keys, shown by `edel settings diff` and undone by `edel settings reset`; the system by `edel rollback`; files by the copy and its list of changes (M8.89) and, where `/data` has it, by history (ADR-013). For this to hold, `edel` itself must be readable by a program without guessing: every state it prints has a form for scripts, every command that changes the machine can show what it would change first, and its exit statuses mean one thing each (M8.91). The commands are the interface; we add no agent interface of our own beside them.

What this cannot cover is said wherever an agent is turned on: nothing undoes what an agent did outside the machine (a mail sent, a purchase), and no undo brings back what it leaked. Rule 2 is the defence there.

### 4. Only a person answers a system question

A password, a deletion, a factory reset and giving an agent more reach are confirmed by a person. Today that holds because those go through the person's own password (doas, and M8.89's confirm). The stronger form, dialogs drawn by the compositor that refuse input made by a program unless it comes from a source the person trusted (a paired phone, an on-screen keyboard, a switch device, the screen reader), is not planned yet; it waits for Alimardon's go and needs its own design, as a rule of real keys only would lock out the people who need those.

### 5. Edel OS favours no AI maker, our own included

Every maker's agent, model or app comes in by the same doors, a container, a Flatpak app, an add-on or a web page, with the same limits and the same tests, and a person can swap one for another. None is installed unasked, and who made it never earns it a private way in, a better place or a softer rule. That holds just as much for one made by the people who make Edel OS: it is offered on the same terms as everyone else's, or not at all. What we list as tested says what was tried and what happened, never which to prefer (M8.94).

## Options Considered

| Option | Verdict |
|---|---|
| A. Rules for the system, agents as add-ons and apps, limits and readable commands | **Recommended.** Lasts while models and agent apps change; costs people who never turn an agent on nothing; builds on what is there (typed keys with diff and reset, rollback, Flatpak's sandbox, dev boxes) |
| B. An assistant or a model service built into the base | Rejected. A background service and a fast-moving dependency for everyone (principles 3 and 4), and a guessing machine where principle 1 needs proof |
| C. Leave M7.9 as it is: an agent is the person | Rejected. One hidden instruction in a web page reaches every file and key |
| D. No agents at all | Rejected. Alimardon wants them offered to the people who choose them (2026-10-06), and Edel OS is never called "AI-free" |
| E. An agent protocol server of our own for `edel` | Not built. A second way to do each thing on a protocol that still changes; the commands with a form for scripts do the same. Revisit when a real agent shows it cannot work without one, and then as a thin wrapper in the add-on, started by the agent, never a service |

## Consequences

- **Easier:** every later agent feature has its place and its test; a person, an administrator and an agent read the same commands and the same settings file; scripts and fleets gain the same forms.
- **Harder:** there will be no built-in assistant on the first start, which some reviews will count as missing; the forms `edel` prints for scripts become a promise that later changes must keep or migrate.
- **Amends M7.9:** "an agent acts as the person who runs it" becomes "an agent has only what the person gave it" once M8.89 lands; until then M8.92's sentence tells people the truth.
- **Revisit:** rule 4's stronger form, proposed in the review of 2026-12-19 and waiting for Alimardon.
- **Settled on 2026-12-22:** the same review proposed that Edel OS "belongs to no AI vendor". Alimardon chose rule 5 instead: it promises how makers are treated, which a test can check, whoever they are.
- **Cost:** this document; M8.91 and M8.92, small steps; M8.89 as already planned.

## Action Items

1. [x] Agents get only the files and keys the person allows (M8.89).
2. [x] `edel` read by scripts and agents alike: a form for scripts, a plan before a change, exit statuses with one owner, the guide on the machine with an `AGENTS.md` and a skill (M8.91).
3. [x] The AI agents add-on says plainly what an agent can reach (M8.92).
4. [ ] Rule 4's stronger form: not planned, waits for Alimardon's go.
5. [ ] The agents people choose work, and a page says which: a tested list (M8.94), with apps' hot keys through the standard portal (M8.93).
6. [ ] An app an agent makes for a person is one Flatpak file they keep, install and share like any app, with no store or toolkit of ours (M10.18).

## Principles check

- **Reliable:** no model on any path that starts, updates or recovers the machine; an agent's reach is small and what it changes can be undone.
- **Simple and modular:** no new part, service or interface; agents are add-ons and apps, and the commands everyone uses are what they use.
- **Efficient:** nothing runs and nothing is held for people who never turn an agent on.
- **Functional:** the same forms serve scripts, fleets and bug reports.
- **Versatile:** any agent from any maker can be added or dropped as a line of the settings file, on the same terms (rule 5).
- **Traded off:** the ease of an assistant that is simply there, and the freedom to change what `edel` prints without a migration.
