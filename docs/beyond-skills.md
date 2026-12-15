# Beyond servers and skills

A design note. Instructions and agents are now built (see [Your agents and instructions](agents-and-instructions.md));
commands, hooks and plugins are not, for the reasons below. It asks whether Patchbay should also give tools their
agent definitions, instructions and commands, hooks and plugins, as
[skillshare](https://github.com/runkids/skillshare) does.

The paths below come from each tool's official documentation as read on 2026-12-14. Nothing was installed or run, so
check a path against the tool before writing code for it. "?" means the documentation didn't confirm it.

## The short answer

| Kind | Worth building | Why |
| --- | --- | --- |
| Instructions | Yes, first | Every tool reads them, and they're plain Markdown, so one source serves all of them |
| Agents | Yes, second | Each gets its own file, but fields like tools and model don't carry between tools |
| Commands | No | Claude Code has folded them into skills and Codex has deprecated its prompts, so skills cover this |
| Hooks | No, for now | They run code, live inside settings files, and one can fire twice across tools |
| Plugins | No, for now | Each tool has its own installer and state, so Patchbay would be a front end to six of them |

## Instructions

One file, or a folder of them, that the person edits once.

| Tool | Where, for every project | A file of Patchbay's own? |
| --- | --- | --- |
| Claude Code | `~/.claude/rules/*.md` | Yes |
| VS Code (Copilot) | `~/.copilot/instructions/*.instructions.md` | Yes |
| Codex | `~/.codex/AGENTS.md` | No: the person's prose file (32 KiB cap) |
| Gemini CLI | `~/.gemini/GEMINI.md` | No |
| opencode | `~/.config/opencode/AGENTS.md`, or the `instructions` list in its config | No |
| pi | `~/.pi/agent/AGENTS.md` | No |
| Cursor | `~/.cursor/rules` (?: user rules are mainly kept in its settings) | ? |

Where a tool takes a folder, Patchbay links a file in, as it links skills. Where it only has one prose file, Patchbay
would keep a marked block in it, leave the rest alone and back the file up first, as connecting a client does.

Watch for reading twice: opencode falls back to `CLAUDE.md`, and VS Code and Cursor read some of Claude Code's files.

## Agents

| Tool | For every project | In a project | Format |
| --- | --- | --- | --- |
| Claude Code | `~/.claude/agents/` | `.claude/agents/` | Markdown, frontmatter |
| Codex | `~/.codex/agents/` | `.codex/agents/` | TOML |
| Cursor | `~/.cursor/agents/` | `.cursor/agents/` | Markdown, frontmatter; also reads Claude Code's |
| VS Code (Copilot) | `~/.copilot/agents/` | `.github/agents/` | Markdown, frontmatter; also reads Claude Code's |
| Gemini CLI | `~/.gemini/agents/` | `.gemini/agents/` | Markdown, frontmatter |
| opencode | `~/.config/opencode/agents/` | `.opencode/agents/` | Markdown, frontmatter |
| pi | none without an extension | | |

`name`, `description` and the prompt carry everywhere (Codex calls the prompt `developer_instructions`). Tool lists,
models and permissions don't, so Patchbay would write the three that carry and let the person add the rest for each
tool, rather than guess at a translation. Cursor and VS Code already read `~/.claude/agents`, so writing their own
copies as well would list an agent twice.

## Hooks and plugins

Hooks sit in `settings.json` for Claude Code and Gemini CLI, have files of their own in Codex, Cursor and VS Code, and
are program code in opencode and pi. Cursor runs Claude Code's hooks by default, so a hook written natively to both
would fire twice. Codex asks the person to trust each new or changed hook.

Plugins differ in manifest, install command and where their state is kept. VS Code can install Claude Code's format.
If this is wanted later, the honest version runs each tool's own command and lists what's installed, and writes no
tool's state itself.

## Checked on 2026-12-15

From the tools' documentation, read, not run:

- Cursor's documentation is now at `docs.grok.com`. Agents: `~/.cursor/agents/`, and it also reads `~/.claude/agents`.
  Its agent frontmatter has no `tools`. Rules: `.mdc` files with `description`, `globs` and `alwaysApply`; a user's
  `~/.cursor/rules` is documented, but a forum thread says it isn't reliably read.
- Antigravity CLI (`agy`) has replaced Gemini CLI for Google AI Pro, Ultra and free users since 2026-06-18. Its user
  config is `~/.gemini/config/` (agents in `agents/`, requiring `name` and `description`), project config `.agents/`.
  It reads `~/.gemini/GEMINI.md` as it was. Whether it still reads `~/.gemini/agents` is unconfirmed.
- Gemini CLI still exists for paid and enterprise use, with the paths in the tables above.

## Decided

Instructions and agents belong in Patchbay, from a source in git and from a team's repository, with a lock and update
checks as skills have. Not built from this note: a folder of the person's own as a source other than a local path,
project installs, and Cursor's rules format.

## Sources

[Claude Code](https://code.claude.com/docs/en/), [Codex](https://learn.chatgpt.com/docs/),
[Cursor](https://docs.grok.com/build/agents-window/), [VS Code](https://code.visualstudio.com/docs/),
[Gemini CLI](https://github.com/google-gemini/gemini-cli/tree/main/docs), [opencode](https://opencode.ai/docs/),
[pi](https://github.com/earendil-works/pi/tree/main/packages/coding-agent/docs).
