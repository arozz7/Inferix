# Quantizing a model

`scripts/quantize` makes a GGUF quantization from a model's original safetensors:

```powershell
.\scripts\quantize\run.ps1 ibm-granite/granite-4.2-8b --type Q6_K
```

It runs these steps and stops at the first problem:

1. **Weights.** Uses the complete copy under `originals`, or downloads it there at one
   pinned revision, checking each large file's SHA256. A folder path works too.
2. **Convert.** llama.cpp's `convert_hf_to_gguf.py` writes a 16-bit GGUF. An earlier
   conversion of the same name is used again.
3. **Imatrix.** Takes the importance matrix that Unsloth, Bartowski or the model's author
   published for exactly this model. If there is none it stops: pass `--imatrix FILE` or
   `--no-imatrix`.
4. **Quantize.** `llama-quantize`, after a dry run to check the disk space.
5. **Finish.** Vision projector (for a vision model), SHA256 file, a checked copy under
   `backup`, and the `[[models]]` lines for `config.toml`. The config is not edited.

Run it again after a failure and it goes on from the files it already made. It does so only
for the same weights (recorded in `work/<name>/source.json`); for others, pass `--name`.

The vision projector step has not yet been run on a real model.

## Setup

1. Make the converter's environment for the llama.cpp release you run:
   `powershell -ExecutionPolicy Bypass -File scripts/quantize/setup.ps1 -Tag b13865 -ToolsDir D:\llama\tools`
2. Copy `scripts/quantize/settings.example.toml` to `settings.local.toml` and set the paths.

The converter source and the llama.cpp build must be the same release.

## What it does not do

- **Unsloth's "UD" files.** This makes the standard quant types. The UD files choose a
  type per tensor by a method of their own.
- **Make an imatrix.** llama.cpp's `llama-imatrix` can, from a text file and a long run.
- **Models llama.cpp cannot convert yet.** The converter says so and stops.
- **Gated models.** Download them with `hf download` first, then give the folder.
- **Delete anything.** The 16-bit file is kept; its path and size are printed.

A model folder that holds `.py` files is refused, because the converter may run them
while it reads the tokenizer. Read them, then pass `--allow-model-code`.

## Tests

`python -B -m unittest discover -s scripts/quantize` (no network or llama.cpp needed).
