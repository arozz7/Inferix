"""Remove reflections from one photograph with WindowSeat, offline.

WindowSeat (Apache-2.0) is a LoRA on Qwen-Image-Edit-2509 (Apache-2.0) that removes the
reflections in a window or glass in one pass. The transformer is a quantised GGUF file, and
its blocks wait in system memory and are moved to the GPU a few at a time, so the program
needs about 3 GB of GPU memory.

Usage: reflection.py --code-dir DIR --model-dir DIR --gguf NAME --input FILE --output FILE

DIR for --code-dir is a checkout of huawei-bayerlab/windowseat-reflection-removal. The
model folder holds the GGUF file, `transformer/config.json`, `vae/` and `lora/` (the files of
windowseat-reflection-removal-v1-0). Nothing is fetched, and no token is read.
"""
import argparse
import json
import os
import shutil
import sys
import tempfile
import time
from pathlib import Path

BLOCKS_PER_GROUP = 2


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--code-dir", type=Path, required=True)
    parser.add_argument("--model-dir", type=Path, required=True)
    parser.add_argument("--gguf", required=True, help="file name of the quantised transformer")
    parser.add_argument("--input", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    return parser.parse_args()


def load_networks(ws, model_dir: Path, gguf: str):
    """The VAE, the transformer with the LoRA added, and the text embeddings."""
    import safetensors.torch
    import torch
    from diffusers import GGUFQuantizationConfig, QwenImageTransformer2DModel
    from diffusers.hooks import apply_group_offloading
    from peft import LoraConfig

    lora = model_dir / "lora"
    vae = ws.load_qwen_vae(str(model_dir), torch.device("cuda"))
    transformer = QwenImageTransformer2DModel.from_single_file(
        str(model_dir / gguf),
        quantization_config=GGUFQuantizationConfig(compute_dtype=torch.bfloat16),
        config=str(model_dir),
        subfolder="transformer",
        torch_dtype=torch.bfloat16,
    )
    transformer.add_adapter(LoraConfig.from_pretrained(str(lora), subfolder="transformer_lora"))
    weights = safetensors.torch.load_file(
        str(lora / "transformer_lora" / "pytorch_lora_weights.safetensors")
    )
    _, unexpected = transformer.load_state_dict(weights, strict=False)
    if unexpected:
        raise SystemExit(f"the LoRA does not fit the transformer: {unexpected[:3]}")
    apply_group_offloading(
        transformer,
        onload_device=torch.device("cuda"),
        offload_device=torch.device("cpu"),
        offload_type="block_level",
        num_blocks_per_group=BLOCKS_PER_GROUP,
        use_stream=True,
    )
    embeds = safetensors.torch.load_file(str(lora / "text_embeddings" / "state_dict.safetensors"))
    return vae, transformer, embeds


def main() -> None:
    args = parse_args()
    sys.path.insert(0, str(args.code_dir))
    import windowseat_inference as ws

    started = time.time()
    vae, transformer, embeds = load_networks(ws, args.model_dir, args.gguf)
    resolution = json.loads((args.model_dir / "lora" / "model_index.json").read_text())[
        "processing_resolution"
    ]
    print(f"loaded in {time.time() - started:.0f}s", flush=True)

    original_visualize = ws.visualize

    def visualize(file_prefix, **kwargs):
        # The script splits a path on "/", which on Windows is "\\".
        return original_visualize(
            file_prefix=os.path.basename(file_prefix.replace("\\", "/")), **kwargs
        )

    ws.visualize = visualize
    with tempfile.TemporaryDirectory() as work:
        folder_in, folder_out = Path(work, "in"), Path(work, "out")
        folder_in.mkdir()
        shutil.copyfile(args.input, folder_in / "photo.png")
        ws.run_inference(
            vae,
            transformer,
            embeds,
            resolution,
            str(folder_in),
            str(folder_out),
            save_comparison=False,
            save_alternating=False,
            batch_size=1,
        )
        shutil.copyfile(folder_out / "photo_windowseat_output.png", args.output)
    print(f"done in {time.time() - started:.0f}s", flush=True)


if __name__ == "__main__":
    main()
