# Phase 68: programs we start end with Inferix

## What and why
A `llama-server` outlived Inferix and kept port 7433, and a stray `sd-server` on 7434 failed an
image request. Phase 21 only reports a held port. `kill_on_drop` and our own shutdown code do not
run when Inferix is closed with its window, ended from the Task Manager or crashes.

## Files
- Created: `src/process_group.rs` (with its test).
- Modified: `src/main.rs` (`serve` joins the job before anything is started), `Cargo.toml`
  (`win32job`, on Windows only; MIT or Apache-2.0), `README.md`.

## Behaviour
On Windows, `serve` puts itself in a job object that ends its processes when its handle closes.
Programs started afterwards, and the programs they start, are in the job. If the job cannot be set
up, Inferix logs a warning and runs as before. Linux and macOS are unchanged.

## Assumptions and risks
- The test kills a stand-in parent and checks that its program ends. It has not been tried by
  killing a running Inferix with models loaded.
- A program that should outlive Inferix would now have to be started outside the job. There is
  none today.
