# What each agent writes down

koon reads agents' own files; it never asks them for anything and never estimates. This
page is what was verified on a real machine (2026-12-04), field by field. When an agent
changes its format, a reader stops finding the field and koon says *unknown*.

| | Claude Code | Codex | OpenCode | Cursor |
|---|---|---|---|---|
| Sessions | `~/.claude/projects/<cwd>/<id>.jsonl` | `~/.codex/sessions/Y/M/D/rollout-*.jsonl` | `~/.local/share/opencode/storage/{session,message,part}` | `~/.cursor/projects/<path>/agent-transcripts/<id>/<id>.jsonl` |
| Folder (cwd) | each line | `session_meta.cwd` | `session` | only the folder name, path flattened with `-` |
| Timestamps | each line | each line | each message | **none** |
| Tokens | `message.usage` per response: `input_tokens`, `output_tokens`, `cache_read_input_tokens`, `cache_creation_input_tokens`. One response spans several lines with the same `message.id`: counted once | `event_msg` `token_count`: `info.total_token_usage`, a running total (the last one counts): `input_tokens` (cached included), `cached_input_tokens`, `cache_write_input_tokens`, `output_tokens` (reasoning included), `reasoning_output_tokens`, `total_tokens`; also `rate_limits` | assistant message `tokens`: `input`, `output`, `reasoning`, `cache.read`, `cache.write` | **none** |
| Cost | **none** | **none** | assistant message `cost` (OpenCode's own price; 0 for unpriced providers) | **none** |
| Model | `message.model` | `turn_context.model` | `modelID` | **none** |
| Tool calls | `tool_use` items with their `input` (`command`, `file_path`) | `function_call` (`arguments` JSON) and `custom_tool_call` (`input`; `apply_patch` names its files) | `part` files | text only |
| Errors | `tool_result` with `is_error: true` | tool output with a non-zero exit code | — | — |
| Live state | `~/.claude/sessions/<pid>.json` and hooks | process only | process only | — |
| Resume | `claude --resume <id>` | `codex resume <id>` | `opencode -s <id>` | no CLI installed (`cursor-agent` absent) |

## Context budget

Cards and handoffs are measured in tokens estimated as **one token per four
characters** (`memory::estimate_tokens`), the usual order of magnitude for English and
code with current tokenizers. It is an estimate and is labelled `~`; it decides what is
dropped to fit, never what is billed.

## Cursor

Cursor's agent transcripts carry only `{role, message: {content}}`: no timestamp, no folder
beyond the flattened project name, no resume command. koon lists them (title = first
prompt, time = file date) and hands off *from* Cursor with a card; handing off *to*
Cursor is unsupported and said so.

## Project Health (`koon health`)

One line per project from facts already read by the existing doctors: Git status, the
newest verified run of each check *on the code as it is now*, `.env` against
`.env.example`, the Capability Doctor (files only), tracker sync errors. Each failing part
names the command with its detail. No tool is launched, no port or MCP server is probed.

## Claude Code `Notification` hook

A real payload, captured on 2026-12-04 (an interactive session left idle, a temporary
`--settings` hook writing stdin to a file): keys `session_id`, `transcript_path`, `cwd`,
`scratchpad_dir`, `prompt_id`, `hook_event_name: "Notification"`,
`message: "Claude is waiting for your input"`, `notification_type: "idle_prompt"`.
koon reads `notification_type` (`permission_prompt` → needs you, `idle_prompt` → your
turn, `elicitation_dialog` / `agent_needs_input` → a question) and `message`; a test
replays this exact shape.
