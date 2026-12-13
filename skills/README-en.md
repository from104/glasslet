# Agent skills

[한국어](README.md)

`glasslet/` is a skill that lets an AI agent drive Calc, Clock, Day, Todo and Memo through `glasslet-cli`. It is in the [Agent Skills](https://agentskills.io) format (`SKILL.md` + `references/`), so one source serves all three tools.

| Tool | Reads from |
|---|---|
| Claude Code | `~/.claude/skills/glasslet/` |
| Codex CLI | `~/.agents/skills/glasslet/` |
| Gemini CLI | `~/.agents/skills/glasslet/` (Agent Skills are experimental there and must be turned on in the settings) |
| claude.ai, ChatGPT | upload a zip. These cannot run commands on the user's computer, so it serves as a reference only |

## Install

In one line, without the repository:

```sh
curl -fsSL https://glasslet.atit.app/skill.sh | sh       # Linux, macOS
```

```powershell
irm https://glasslet.atit.app/skill.ps1 | iex            # Windows
```

It copies `skills/glasslet` of one pinned commit into the two folders above, and moves files into place only after each matches the SHA-256 written in the script. Run again, it leaves the same commit as is and swaps in a new pin. Folders and links it did not make are left alone. To remove: `sh -s -- --remove`; on Windows `& ([scriptblock]::Create((irm https://glasslet.atit.app/skill.ps1))) -Remove`. The skill calls `glasslet-cli`, so install the Suite first. `tools/install/pin-skill.sh` moves the pin.

From the repository:

```sh
tools/agent-skill/install.sh            # links skills/glasslet into the two folders above
tools/agent-skill/install.sh --remove   # removes the links
tools/agent-skill/install.sh --zip glasslet-skill.zip
```

The links follow the checkout, so a pull updates the skill.

## Layout

- `glasslet/SKILL.md`: written by hand. Finding the binary, `--json`, ids, dates, exit codes, the trash, commands that need the user's yes, and common commands per app. It is read by agents, so it is in English; its `description` carries Korean words so Korean requests match it.
- `glasslet/references/*.md`: generated from the `glasslet-cli` help. Do not edit; rebuild with `tools/agent-skill/gen.sh`. `--check` only compares.

An install older than the checkout may lack commands, so the skill has the agent read the installed `--help` before a command it has not used yet.
