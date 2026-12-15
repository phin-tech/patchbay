# Your agents and instructions

Patchbay keeps **agent definitions** and **instructions** from git the way it keeps skills: add them from a source,
and it records where they came from, checks for changes, shows what to read first and writes them where each tool on
your Mac reads them.

An **agent definition** is one Markdown file with `name` and `description` in its frontmatter and a prompt after it,
which a tool hands work to. An **instruction** is one Markdown file of advice every session reads.

## Adding

```sh
patchbay agents add owner/repo                 # lists what's there
patchbay agents add owner/repo --name reviewer # or --name '*'
patchbay instructions add git@git.example.com:acme/rules.git
patchbay agents list | check | update | audit | remove <name>
```

The source is anything `patchbay skills add` takes: `owner/repo`, a git URL or a folder (`owner/repo@name` picks one).
Agents are looked for in `agents/`, `.claude/agents/`, `.github/agents/`, `.cursor/agents/`, `.gemini/agents/` and
`.opencode/agents/`; instructions in `instructions/`, `rules/`, `.claude/rules/` and `.github/instructions/`. An agent
with no `name` or `description` is passed over, since no tool would list it. In the app they're under **Agents** and
**Instructions**.

## Where they go

Only tools found on this Mac are written to (Claude Code if there are none).

| | Agent definition | Instruction |
| --- | --- | --- |
| Claude Code | `~/.claude/agents/<name>.md`, as it is | `~/.claude/rules/<name>.md`, as it is |
| Codex | `~/.codex/agents/<name>.toml` | block in `~/.codex/AGENTS.md` |
| Gemini CLI | `~/.gemini/agents/<name>.md` | block in `~/.gemini/GEMINI.md` |
| opencode | `~/.config/opencode/agents/<name>.md` | block in `~/.config/opencode/AGENTS.md` |
| Cursor | reads Claude Code's | `~/.cursor/rules/<name>.mdc`, always applied |
| Antigravity | `~/.gemini/config/agents/<name>.md` | reads `~/.gemini/GEMINI.md` |
| VS Code | reads Claude Code's | `~/.copilot/instructions/<name>.instructions.md` |
| pi | none | block in `~/.pi/agent/AGENTS.md` |

Claude Code gets the file untouched, so fields only it reads, like `tools` and `model`, are kept. The others get the
name, description and prompt, because those fields don't mean the same thing in each tool. Cursor and VS Code read
Claude Code's agents folder already, so they get no copy of their own.

A block looks like this, in a file that is otherwise yours, which Patchbay copies to `AGENTS.md.patchbay-backup` once
before the first one goes in:

```
<!-- patchbay:begin style -->
Write in plain sentences.
<!-- patchbay:end style -->
```

## What it leaves alone

- A file you wrote with the same name is never overwritten: adding is refused, and nothing is written.
- One you edited after Patchbay wrote it is left as it is when you update or remove it, and the command says which.
- Text in your `AGENTS.md` outside Patchbay's blocks is never touched.
- A team dropping one never removes it from your Mac.

## Reading before you trust

The same check as for skills runs over each file before it's installed and again on what an update would bring: text
aimed behind your back, commands that run what they download, reaches for your keys, and characters you can't see.
It warns and refuses nothing, and finds known shapes only. An agent's prompt is as much an instruction as a skill's.

## Updating

`check` asks each source's remote for its commit and fetches only those that have moved. `update` lists what changed
with its findings, then writes only what it listed.

## The record

`~/.config/patchbay/definitions-lock.json` holds each one's source, commit, the hash of its file and the hash of what
was written where. Nothing else uses it, so unlike skills there's no `npx` tool to share it with. If it can't be read,
Patchbay leaves it and says so rather than starting again.

## From a team

A team's `patchbay.toml` lists them under `[agents]` and `[instructions]`; see [Your team](teams.md).

## Not built

Commands, hooks and plugins are not kept: see [Beyond servers and skills](beyond-skills.md) for why. Project installs
aren't built either. Cursor's documentation says rules in `~/.cursor/rules` stay on the machine, but a forum thread reports
the app doesn't always pick them up, so check one appears under Cursor's rules before relying on it.
