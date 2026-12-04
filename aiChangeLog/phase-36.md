# Phase 36: models to watch and tests through WSL

Plan: [`docs/plan-wsl-tests.md`](../docs/plan-wsl-tests.md), approved 2026-12-01.
No Rust code changed.

## Files

| File | Purpose |
|------|---------|
| `docs/models-to-watch.md` | new: specialized models tracked for later use, not benchmarked |
| `docs/plan-wsl-tests.md` | new: the plan, with the W0 and W2 results |
| `scripts/lab/make_pages.py`, `test_make_pages.py` | five generated test pages; a test that two runs give identical files |
| `scripts/lab/run_docling_model.py` | runs a Granite Docling V2 model over the pages and checks the expected text |

## What was installed in WSL (existing Ubuntu 24.04, no new distro)

- apt: `vulkan-tools`, `clinfo`, `mesa-utils`, `pciutils` (and their dependencies).
- `~/inferix-lab/` (about 16 GB): Python virtual environment, Hugging Face cache, test
  pages, results. To remove it: delete that folder. The apt packages can be removed with
  `apt remove`.
- Nothing else was changed. The old CUDA installers and the stale NVIDIA 580 libraries in
  the Ubuntu were left alone.

## Findings

- WSL shows three DirectX adapters (B70, RTX 4070 Ti Super, UHD 770), but Ubuntu's Mesa
  has no Direct3D-to-Vulkan driver and no OpenCL or Level Zero runtime is installed, so
  only the CPU renderer shows in Vulkan. The Intel compute stack is not tested (W1).
- Granite Docling V2 500M and 2B both work in WSL on the 4070 and read the five test
  pages correctly, 1.0 to 1.8 s per page.
- PyTorch with CUDA 13 crashed on the first GPU call in this WSL; CUDA 12.8 works.

## Risks

- The test pages are small, clean and generated. They show that the models run, not how
  accurate they are on real documents.
- The `scripts/lab/` scripts were run only in this WSL, with these package versions.
