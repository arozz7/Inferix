# Phase 63: say why chat is waiting

## What and why
Twisted Studio saw chat requests answered 503 for 11 to 13 minutes after picture jobs, three
times, and the answer only ever said "model switching in progress, retry in a few seconds".

The log of 2026-12-25 shows what happens. At 15:01 a video job took the GPU and stopped the
language model. Six more video jobs were queued over the next 12 minutes, then a burst of picture
jobs from 15:38 to 15:43. Chat is held while any job is waiting or running and for the 60 s quiet
period after the last one, so there was never a quiet minute; the language model began loading at
15:44:41 and was ready at 15:46:07. Chat was held for 45 minutes and every 503 read the same.
Nothing was logged for the held requests.

So the wait is by design, but the client could not tell a queue of jobs from a model load, and the
server's log could not show it afterwards. Which job made which request wait is still unknown for
the three 11 to 13 minute episodes, since no timestamps were kept for the held requests.

## Files
- New: `src/server/hold.rs` (`Hold`: media jobs, quiet period, model loading; each with a code, a
  message and a `Retry-After`) and `hold_tests.rs` (4 tests).
- Modified: `src/server/media/slot.rs` (`ChatGate::Busy` carries a `Wait`: how many jobs, or how much
  of the quiet period is left), `slot_tests.rs`, `src/server/gpu_host.rs` (`hold_for_model` returns
  the reason and logs "chat request held" with it), `src/server/routes/mod.rs` (`retry_later` takes
  the `Hold`; 1 test), `openai.rs` and `anthropic.rs`, and `README.md` (the 503 behaviour).

## Behaviour
A held chat request still gets 503, now with:
- `Retry-After`: 30 s while media jobs run (their end is not known), the time left of the quiet
  period (between 5 and 60 s), or 15 s while a model loads. It was a fixed 10.
- An error message that names the cause and the usual wait, and for the OpenAI API a `code`
  (`media_jobs_running`, `waiting_for_quiet_period` or `model_loading`) and `retry_after_seconds`.
- An info line `chat request held` with the reason, for each held request.

## Assumptions and risks
- The estimates in the message ("one to three minutes") come from loads of 45 s to 2.5 min seen in
  the logs; a different model can take longer.
- A client that retried every 10 s now waits 15 to 30 s between tries. Clients that ignore
  `Retry-After` are unaffected.
- The held-request log line appears once per attempt, so a client that retries every few seconds
  adds a line each time.
