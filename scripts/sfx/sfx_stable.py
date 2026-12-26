"""The Stable Audio Open engine for sfx_worker.py."""


def load(model_dir: str):
    """Load Stable Audio Open onto the GPU; returns a SoundMaker."""
    from sfx_worker import SoundMaker, stage

    stage("importing torch")
    import torch

    stage("importing diffusers")
    from diffusers import StableAudioPipeline

    stage("reading the model onto the GPU")
    pipe = StableAudioPipeline.from_pretrained(model_dir, torch_dtype=torch.float16).to("cuda")

    def render(request: dict, attempt: int):
        generator = torch.Generator("cuda").manual_seed(request["seed"])
        audio = pipe(
            request["prompt"],
            negative_prompt=request["negative_prompt"] or None,
            num_inference_steps=request["steps"],
            audio_end_in_s=request["duration_seconds"],
            num_waveforms_per_prompt=1,
            generator=generator,
        ).audios
        return audio[0].T.float().cpu().numpy()

    return SoundMaker(render, int(pipe.vae.sampling_rate))
