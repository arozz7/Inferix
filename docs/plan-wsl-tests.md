# Plan: tests through WSL (draft, not approved)

Status: **approved 2026-12-01** (all four decisions, as recommended). W0 done, see
"W0 result". W1.1 needs a further yes: it installs more than the diagnostic packages.

## Goal

Find out what the existing WSL2 Ubuntu can add to Inferix testing:

1. Whether the Arc Pro B70 is usable from Linux inside WSL (Intel compute stack).
2. Whether non-GGUF models (Granite Docling V2) run there, on the RTX 4070 Ti Super.

No new distro. All work happens in the existing Ubuntu, in one new folder.

## Facts checked (2026-12-01, read-only)

- WSL 3.0.5.0, kernel 6.18.58.1, Windows 11 build 26200. Ubuntu 24.04.2, Python 3.12.3.
- RTX 4070 Ti Super visible (`nvidia-smi`). `/dev/dxg`, `/dev/dri/card0` and
  `/dev/dri/renderD128` exist. Which GPU `renderD128` is has not been checked.
- 62 GB RAM, 164 GB free on a 1.3 TB disk (87% full). No `uv`, no Docker in this distro.
- Home folder holds about 12 GB of 2024 CUDA and cuDNN installers. Not touched.
- Earlier results (see `docs/model-results.md` and the project notes): SYCL on Windows
  was slower than Vulkan (312 against 829 tok/s read, same decode).

## Rules

- No new WSL distro. No `wsl --export`, `--unregister` or `wsl --update`.
- No `apt upgrade` of the whole system. Install only the named diagnostic packages.
- Python packages go into one virtual environment under `~/inferix-lab/`. Nothing goes
  into system Python.
- Delete nothing, including the old installers.
- One GPU job at a time; no Inferix model loaded on the 4070 during a run.
- No edits to `config.toml` or to files on the Windows side. Test documents must be
  harmless (generated, not private).
- Results go to `docs/models-to-watch.md`, not into the model score table.

## Phase W0: look at the GPUs (read-only, about 30 minutes)

| Task | Done when |
|------|-----------|
| W0.1 Install `vulkan-tools`, `clinfo`, `mesa-utils` (small, via apt) | the commands exist |
| W0.2 List devices with `vulkaninfo --summary`, `clinfo -l` and `ls -l /dev/dri/by-path` | each GPU the distro can see is written down |
| W0.3 Check the Windows Intel driver version against Intel's WSL notes | version and verdict written down |

Decision point: **if the B70 does not appear, stop the Intel part here** and record it.
Native Linux (a separate boot) is the only way left, and needs its own plan.

### W0 result (2026-12-01)

Installed with apt: `vulkan-tools`, `clinfo`, `mesa-utils`, `pciutils`.

- WSL exposes **three** DirectX adapters (PCI vendor 0x1414, "Microsoft Basic Render
  Driver"). Windows has three GPUs: Arc Pro B70 (driver 32.0.101.8976), RTX 4070 Ti Super
  and UHD 770. So the B70 is probably one of the three; not yet identified by name.
- `vulkaninfo` sees only the CPU renderer (llvmpipe). Ubuntu's `mesa-vulkan-drivers`
  has no Direct3D-to-Vulkan driver, so Vulkan on the real GPUs does not work as installed.
- `clinfo` lists no OpenCL platform. `/usr/lib/wsl/lib` holds only NVIDIA and DirectX
  libraries, no Intel ones.
- Ubuntu's own `intel-opencl-icd` is version 23.43, too old to trust for a 2026 card.
  Intel's current release is 26.44.40734.8 (2026-11-26): `intel-opencl-icd`,
  `libze-intel-gpu1`, `libigdgmm12`, plus the graphics compiler (IGC) from a separate
  Intel release, and the Level Zero loader.

Verdict: the decision point is passed (the adapters are visible), but the Intel compute
stack is not installed. W1.1 means installing about six Intel packages from GitHub
releases into the system, which is more than the diagnostic tools approved so far.

### W2 result (2026-12-01)

W2.1 to W2.4 done. `~/inferix-lab/` holds `venv` (Docling 2.155, Transformers 5.25,
PyTorch 2.11 + CUDA 12.8), `hf` (model cache), `pages`, `results`, `lab` (scripts).
It takes about 16 GB. Both models read the five pages correctly; numbers are in
`docs/models-to-watch.md`. W2.5 (258M GGUF through Inferix) needs a `config.toml` entry,
so it waits for the user. W2.6 (vLLM) not started: it would add several GB and may replace
PyTorch in the venv.

## Phase W1: Intel compute in WSL (W0 passed; W1.1 awaits a yes)

| Task | Done when |
|------|-----------|
| W1.1 Install Intel's compute runtime and Level Zero packages in the venv or via apt, as Intel's WSL guide says | `sycl-ls` or `clinfo` lists the B70 |
| W1.2 Run llama.cpp Vulkan (Linux build) on a small GGUF, B70 only, in WSL | tokens/s written down |
| W1.3 Same GGUF, same flags, through Windows Vulkan | tokens/s written down, compared |

Decision point: if WSL is not close to Windows Vulkan, stop. The earlier SYCL result says
not to expect a gain from SYCL.

## Phase W2: Granite Docling V2 on the 4070 (independent of W0 and W1)

| Task | Done when |
|------|-----------|
| W2.1 Make `~/inferix-lab/venv`; install `docling` and `transformers` | `import docling` works |
| W2.2 Generate 5 test pages (a table, a formula, a code block, two columns, a scan-like image) | files saved under `~/inferix-lab/pages/` |
| W2.3 Run `granite-docling-v2-500m` on them; save Markdown and timings | output and pages per second written down |
| W2.4 Run `granite-docling-v2-2b` the same way | same |
| W2.5 Run `granite-docling-258M` through Inferix (GGUF) on the same pages | same, for comparison |
| W2.6 Optional: serve the 2B with vLLM in the venv | works or does not; time per page |

Check each output by eye against the page. No scoring suite is planned: these models are
tools, not chat models (see `docs/models-to-watch.md`).

## Tests written before code

Nothing here changes the Rust code, so no unit tests. The W2 page generator gets one check:
it writes the same five files every time.

## Documents

- `docs/models-to-watch.md`: findings per model, marked as measured on WSL.
- `aiChangeLog/phase-36.md`: what was installed, where, and how to remove it.
- Memory notes updated.

## Not in this plan

- Adding a second backend to Inferix (vLLM or other). That is a separate phase and needs
  its own plan and the user's decision on scope.
- Booting native Linux.

## Decisions for the user

| # | Question | Recommended |
|---|----------|-------------|
| 1 | Install the small diagnostic packages with apt in the existing Ubuntu? | Yes |
| 2 | Allow about 10 to 15 GB under `~/inferix-lab/` for the venv and models? | Yes |
| 3 | Order: W0 first, W2 alongside, W1 only if W0 is positive? | Yes |
| 4 | Test pages: generated ones, or documents the user names? | Generated |
