"""The MOSS-SoundEffect v2.0 engine for sfx_worker.py.

The model always denoises a fixed-length latent and the clip is cut from it, so a short
latent is much faster (a 5 s clip takes about 4 s in a 10 s latent, 60 s or more in the
default 30 s one). Latents that are barely longer than the clip sometimes give pure silence,
so the latent is the clip plus a margin, and widens on each retry.
"""

import math
import os
import sys

# The model's longest latent, in seconds.
LATENT_LIMIT = 30
# What each retry adds to the latent, in seconds.
RETRY_WIDENING = 2


def latent_seconds(clip_seconds: float, margin: float, attempt: int) -> int:
    """The latent to denoise for a clip, in whole seconds, never above the model's limit."""
    wanted = math.ceil(clip_seconds + margin + RETRY_WIDENING * attempt)
    return min(wanted, LATENT_LIMIT)


def load(model_dir: str, code_dir: str, margin: float):
    """Load MOSS-SoundEffect v2.0 onto the GPU; returns a SoundMaker."""
    # The compile step is slow to start and breaks on some Windows set-ups.
    os.environ.setdefault("TORCHDYNAMO_DISABLE", "1")
    sys.path.insert(0, code_dir)
    from sfx_worker import SoundMaker, stage

    stage("importing torch")
    import torch

    stage("importing the MOSS code")
    from moss_soundeffect_v2 import MossSoundEffectPipeline

    stage("reading the model onto the GPU")
    pipe = MossSoundEffectPipeline.from_pretrained(
        model_dir, torch_dtype=torch.bfloat16, device="cuda"
    )

    def render(request: dict, attempt: int):
        seconds = request["duration_seconds"]
        audio = pipe(
            prompt=request["prompt"],
            negative_prompt=request["negative_prompt"],
            seconds=seconds,
            num_inference_steps=request["steps"],
            cfg_scale=4.0,
            seed=request["seed"],
            max_inference_seconds=latent_seconds(seconds, margin, attempt),
            progress_bar_cmd=lambda items: items,
        )
        return audio[0].detach().float().cpu().numpy().T

    return SoundMaker(render, int(pipe.sample_rate), LATENT_LIMIT)
