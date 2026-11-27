# Phase 26 — Recover bare leading tool-call name (no key label at all)

## Goal
Fix another malformed tool-call shape observed in production that still fell
through to the raw-text fallback:

```
WARN failed to parse tool_call JSON — emitting raw text instead of dropping it
json={"bash", "arguments": {"command": "cd /path/to/project && ls -la 2>&1 | head -60"}}
```

## Why
Phases 15 and 23 recovered progressively more mangled key/value shapes
(`"name="bash"`, `"function=read"`), but all of them assumed the model at
least emitted *some* form of a `"name"` or `"function"` key literal.  Here
the model dropped the key entirely and left the name as a bare positional
string — `{"bash", "arguments": {...}}` instead of
`{"name": "bash", "arguments": {...}}`. `extract_value_after_key` searches
for the literal substrings `"name` / `"function`, neither of which appear
in this buffer, so `ext_name` stayed `None` and `try_parse_tool_call`
returned early via `let name = ext_name?;` — before ever reaching the
`arguments`-extraction loop, even though the nested `arguments` object was
itself well-formed JSON.

Impact: this wasn't just a log warning — the agent's `bash` call (a
directory listing) was lost as an executable action; the client received
inert text instead of a tool invocation.

## Files Modified
| File | Change |
|------|--------|
| `src/server/stream_parser.rs` | Added `extract_bare_leading_name(buf)`: finds the first `{`, checks whether the first quoted string inside it is followed by a comma (not a colon — a colon means it's an ordinary key, already handled elsewhere), and if so treats that string as the recovered name. Wired in as a final fallback in `try_parse_tool_call`, after the key-based and XML-tag lookups, so it only fires when those find nothing. No change needed to the existing `arguments` extraction loop — it already recovers the nested `{"command": ...}` object once a name is found. 1 new unit test reproducing the exact production input. |

## Behavior Changes
- `{"bash", "arguments": {"command": "..."}}` now parses fully: `name: "bash"`, `arguments: {"command": "..."}`.
- Any other malformed tool call using this "bare value, no key" shape for its name benefits too, since the check isn't specific to `"bash"`.
- All three prior recovery paths (phase 15, phase 23) and the raw-text
  last-resort fallback are unchanged — this phase only adds one more
  recoverable shape ahead of them.

## Assumptions & Risks
- `extract_bare_leading_name` only inspects the *first* quoted string after
  the first `{`. If a future malformed output nests an unrelated string
  before the name (not seen in production so far), it would misfire — same
  residual risk profile as the other lightweight recovery heuristics in
  this file.
