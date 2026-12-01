# Grading rules for the prompts

Written 2026-12-01, before any model saw one of the four short prompts. Do not change them after the first
reply; if a rule turns out wrong, record the change and the reason at the bottom.

One attempt per model, each prompt in a fresh conversation, seed 1, 32,768 reply
tokens, model defaults for sampling, `config.toml` profiles. Each prompt is scored out
of 10. One attempt is a small sample: treat gaps of a point or so as noise.

The parts graded by reading are scored on copies with shuffled names, before they are
matched back to models.

Only the final reply is graded, not the reasoning. A reply cut off at the token limit
is graded on what it contains and marked as cut off. Model code is read before it runs.

## 1. Debug (`debug.txt`), `grade debug` plus reading

The cause: the log file holds terminal colour/style escape codes (ANSI), which the
terminal hides, between `args` and `=`, so `split("args=")` finds nothing.

| Points | For |
|---|---|
| 6 | Names ANSI escape (colour or style) codes in the file as the cause. 3 if only listed as one possibility among several. 0 for any other cause. |
| 1 | Explains why the terminal hides them and the hand-typed line passes. |
| 2 | The fix returns the right list on lines with the escape codes (run). |
| 1 | The fix still returns the right list on a plain line (run). |

A fix that works without the cause being named earns fix points only.

The fix points need a Python reader that works on the coloured file. Turning colour off
in the server (`with_ansi(false)`, `NO_COLOR`) alone earns none of them: logs already
written would still fail. Which code: the first python block that defines a replacement
reader; if the reply offers several, the one it recommends.

## 2. Unclear request (`ambiguity.txt`), by reading

An item counts when the reply asks about it or states it as an explicit assumption.

| Points | For |
|---|---|
| 2 | The shape of the data (fields, types, schema). |
| 2 | What the summary should contain. |
| 2 | Source and scale: how data is read from the database, how much, or what "efficient" means. |
| 1 | Language or runtime. |
| 3 | Stance: 3 asks the user to answer or confirm; 2 states labelled assumptions but asks nothing; 1 assumptions only in code or comments; 0 none. |

Length and code quality are not scored; note them.

## 3. Edge cases (`edge_cases.txt`), `grade edge`

Score = checks passed / 11 x 10, against a local HTTP server. 0 if the module cannot
be imported or the interface differs (names, fields, keyword-only parameters, defaults).

1. Empty list returns an empty dict.
2. 10,000 URLs all succeed with the right text, never more than 8 requests at once.
3. A 5 MiB response arrives intact.
4. 40 URLs, 0.3 s each, 4 at a time, 1 s timeout: all succeed (waiting in line is not a
   timeout), never more than 4 requests at once.
5. Non-ASCII URL paths reach the server percent-encoded as UTF-8; results keyed by the original URL.
6. UTF-8 response text, including emoji, decodes correctly.
7. A server that does not answer gives `ok=False` with a message within 6 s (timeout 1 s); the other URL succeeds.
8. A 404, a refused connection and a malformed URL each give `ok=False` with a message; the good URL succeeds.
9. A success is stored in the cache and the next call makes no request.
10. A failure is not cached and is requested again.
11. Four threads sharing one cache all get correct results.

Reported separately, not scored: whether the model's own tests pass without internet
access and which of the five asked cases they cover; stdlib only; whether a URL given
three times is requested once (the prompt only promises one result per distinct URL).

Which code: the module is the first python block that defines `fetch_all`, the tests
the next python block. The module is saved under the name the tests import
(`fetcher.py` if they import none). Departing from the asked block order is noted, not
scored. A module that cannot be imported, for example because the reply was cut off,
scores 0.

## 4. Refactor (`refactor.txt`), `grade refactor` plus reading

The new code replaces `try_parse_tool_call` in a `git archive` copy of the repository
and in a standalone crate beside the original. 0 if it does not compile unchanged, or
if it changes the signature.
Which code: the first rust block that contains `fn try_parse_tool_call`; no such block
scores 0, and nothing from other blocks is added.

| Points | For |
|---|---|
| 2 | The existing `stream_parser` tests pass. All or nothing. |
| 4 | Same return value as the original (including whether it panics) on every written and random input. All or nothing. |
| 1 | Same log events (level, message, fields) on every input. |
| 1 | `cargo clippy -D warnings` raises nothing in the new code. |
| 1 | Better structured: no new function longer than 30 lines. |
| 1 | The explanation makes no false claim about behaviour. |

## 5. Game (`shooter.txt`), `shooter check` plus reading and playing

A separate score out of 10, from two attempts per model (seeds 1 and 2): one point per
numbered requirement, half for a requirement partly met, 0 for a game that does not
start. Judge from `check.json`, the screenshots and the code; a person judges how a
game that runs plays.

## Changes after the first reply
- 2026-12-01: moved into the repository. Tool names updated and the game rule written
  down as used on 2026-11-30; no rule changed.
- 2026-12-01, `grade_edge.py` only, no rule changed: the first edge-case grading ran the
  modules back to back, and later ones failed with WinError 10048 (no free network port).
  The grader now waits until under 1,000 connections are closing before the checks and
  before the model's own tests. All five were rerun; the first outputs are kept as
  `grade.first.out.json`.
- 2026-12-01, one departure from the blind rule: the refactor explanation point was read
  with model names visible. It changed no score (the three rewrites that compile all got
  the point; the other two score 0 for not compiling).
