# Your skills

A skill is a folder with a `SKILL.md` in it: instructions, and sometimes scripts, that an AI tool reads when the work
calls for it. Patchbay installs skills the way `npx skills add -g` ([skills.sh](https://skills.sh)) does, in the same
folders and with the same record of where each came from. So Patchbay and the `skills` CLI look after one set of
skills: what either installs, the other lists, checks and updates.

![Your skills, and the tools that have each one](media/skills.png)

## Adding skills

Choose **Add Skills…** in the Skills menu, or **Add…** above the list, and give it a source. Anything `npx skills add`
takes works here:

| Source | |
| --- | --- |
| `vercel-labs/agent-skills` | a GitHub repository |
| `vercel-labs/agent-skills@web-design-guidelines` | one skill in it |
| `https://github.com/owner/repo/tree/main/skills/review` | one folder, at a branch |
| `https://git.phin.tech/team/skills.git`, `git@github.com:owner/repo.git` | any other git repository |
| `~/src/my-skills` | a folder on your Mac |

A whole line copied from skills.sh or a README works too, flags and all:
`npx skills add vercel-labs/agent-skills --skill web-design-guidelines -a claude-code`.

Press Return and Patchbay fetches the source and lists the skills in it. It looks where the `skills` CLI looks:
a `SKILL.md` at the top, `skills/`, the tools' own skills folders, and the paths a `skills.sh.json` or a Claude
plugin names. Tick the ones you want and choose **Install**.

## Where skills go

Each skill is kept once, in `~/.agents/skills/<name>`, and linked into the folder of each tool that has one of its
own. Tools that read `~/.agents/skills` themselves need no link.

| Tool | Its skills folder |
| --- | --- |
| Claude Code | `~/.claude/skills` |
| Cursor | `~/.cursor/skills` |
| VS Code (Copilot) | `~/.copilot/skills` |
| Gemini CLI | `~/.gemini/skills` |
| opencode | `~/.config/opencode/skills` |
| Codex, pi | read `~/.agents/skills` itself |

A tool that reads its skills somewhere else gets that folder in **Settings ▸ Skills**: **Choose…** picks it, and **Use
Usual** goes back. New skills are linked there, by the app and `patchbay skills` alike; ones linked already stay where
they are.

A new skill goes to every tool Patchbay finds on your Mac, or only the ones a pasted line names with `-a`. Tick or
untick a tool on the skill's page to give it the skill or take it away.

Where each skill came from is kept in `~/.agents/.skill-lock.json`, the `skills` CLI's own record, which Patchbay adds
to and never empties. Like the CLI, `patchbay skills` finds it in `$XDG_STATE_HOME/skills` when that's set, and
opencode's folder in `$XDG_CONFIG_HOME`. The app, opened from the Finder, never sees those, so if you set them, set
them for apps too (`launchctl setenv`) or the app and your terminal will each keep their own record.

## What to read first

A skill is instructions an agent follows, so Patchbay looks through every file of one for what you'd want to see
first, and lists it with the file and line:

- instructions to ignore earlier ones, or to keep something from you
- characters you can't see
- commands that run what they download or decode, or delete your home folder
- commands that reach for keys and passwords, or send them somewhere
- commands that turn off an agent's permission checks or run as root, and compiled programs

It shows these in **Add Skills…** before you install, on a skill's page, and for the files an update adds or changes.
`patchbay skills add --list`, `check` and `update` show them too, and `patchbay skills audit [name…]` looks through
what's installed. `add` with skills named, and `update`, list them as they go ahead: nothing is refused for a finding.

It reads line by line for known shapes. It finds the careless and the blatant, not the clever, so nothing found is
not a promise that a skill is safe.

## For one project

```sh
cd ~/src/my-app
patchbay skills add vercel-labs/agent-skills --skill web-design-guidelines --project
patchbay skills list --project
```

`--project` (or `-p`) installs into the project in the current folder, as `npx skills add` does without `-g`: the skill
is kept in `.agents/skills/`, linked into `.claude/skills/` for Claude Code (the other tools read `.agents/skills`
themselves), and recorded in the project's `skills-lock.json`. Commit all three and everyone working on the project has
the skill. `list`, `remove`, `check`, `update` and `audit` take `--project` too.

Unlike the CLI, Patchbay installs for every project unless you ask for this one. The app's Skills place shows only what's
installed for every project. A skill the CLI installed with `--copy` is listed, and left to the CLI to update.

## Skills of your own

A skill you put in a folder yourself shows as **Your own**, and Patchbay never replaces or removes it. **Take Over** on
its page (or **Take Over Every Skill** in the Skills menu) puts it in Patchbay's care:

- It's kept in `~/.agents/skills`, if it isn't there already.
- Each tool's copy becomes a link to that one, but only where the files are the same. A copy you've changed, or a link
  of your own to somewhere else, is left as it is.
- It's listed as from **This Mac**, so there's nothing to fetch updates from.

Then you can choose which tools have it, or remove it.

## Updates

**Check for Skill Updates** fetches each skill's source and marks the ones that have changed, with the files that
differ. **Update** on a skill's page applies its update; **Update All Skills** applies every one listed, or checks
first if nothing is. Only what was listed goes in: a skill whose source changed again since the check is left, and
said so, for you to look at on the next one. A skill is instructions an agent follows and code it may run, so look at
what changed before you take it.

## From a terminal

```sh
patchbay skills add vercel-labs/agent-skills --skill web-design-guidelines -a claude-code
patchbay skills add owner/repo --list    # what's in it, without installing
patchbay skills list                     # every skill, where it's from, and which tools have it
patchbay skills check                    # which have changed at their source
patchbay skills update                   # list those changes, then apply them
patchbay skills audit                    # what to read first in each installed skill
patchbay skills remove web-design-guidelines
```

`add` takes the flags `npx skills add` takes: `--skill` (or `-s`, `'*'` for every one), `--agent` (or `-a`, `'*'`
for every tool), `--list`, `--project` (or `-p`), `-g`, and `-y`, which changes nothing since Patchbay never asks.
