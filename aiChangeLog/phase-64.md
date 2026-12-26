# Phase 64: see where a sound model's load is

## What and why
MOSS-SoundEffect did not finish loading within its 10 minute limit, and the log showed nothing
between starting the worker and stopping it: the worker's ordinary output is logged at debug
level.

A cold load from a hard disk, timed with the GPU hidden, took 462 s: 103 s to import torch,
144 s to import the MOSS code and 215 s to read the weights. A real load also starts the GPU
and moves the model to it, so anything else using the disk can push it past the limit. Stable
Audio Open loads from the same disk had taken from 8 s to 575 s. The remedy is where the files
are kept, not the code; this phase makes a slow load visible.

## Files
- `scripts/sfx/sfx_worker.py`: `stage()` prints a line marked `[load]`; `sfx_moss.py` and
  `sfx_stable.py` call it before each step; `test_sfx_worker.py` (1 test).
- `src/server/llama_output.rs`: `sd_level` logs `[load]` lines at info (1 test).
- `README.md`: the MOSS load time and the `[load]` lines.

## Behaviour
Each sound worker start logs a few `[load]` lines. Time limits are unchanged.

## Assumptions and risks
- The last `[load]` line names the step in progress, not why it is slow.
