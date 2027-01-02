# Phase 76: quantize a model from its safetensors

## Why
Quantized files came only from other publishers. This makes our own from the original
weights, with the publisher's importance matrix.

## Files
- New: `scripts/quantize/` (`quantize.py`, `originals.py`, `imatrix.py`, `steps.py`,
  `test_quantize.py`, `run.ps1`, `setup.ps1`, `settings.example.toml`), `docs/quantizing.md`
- Changed: `.gitignore` (the local settings), `README.md` (a pointer to the docs)

## Behaviour
See `docs/quantizing.md`. It writes no config and deletes nothing. It refuses to
overwrite an output, to use an imatrix measured on another model, and to start a
download while another one is writing into the same folder.

## Assumptions and risks
- The converter reads tokenizers with `trust_remote_code`, so folders with their own
  Python files need `--allow-model-code`.
- `scripts/dev/verify.ps1` does not run these Python tests.
- The vision projector step is untested on a real model.
- A run that finds its quantized file already there finishes the projector, checksum and
  backup without quantizing again, whatever imatrix it is given.

## Proof
`ibm-granite/granite-4.2-8b` to Q6_K, compared with the publisher's Q6_K: same tensor
names, sizes and types, same chat template, same answers to a sum and a tool call, a
working function from both. Wording differs: the two used different imatrix files.
`llama-quantize` had no imatrix data for the embedding and output tensors.
