"""Rename a diffusers-format FLUX.2 LoRA to the layer names stable-diffusion.cpp reads.

    python convert_lora.py in.safetensors out.safetensors

Needs `torch` and `safetensors`. LoRAs are usually published with diffusers' layer names, of
which sd-server applies about a third, without an error. Layers that have no counterpart
(`norm_out`) are left out and listed.
"""
import re, sys
import torch
from safetensors.torch import load_file, save_file

source = {k.removeprefix("transformer."): v for k, v in load_file(sys.argv[1]).items()}
out, used = {}, set()
P = "diffusion_model."


def pair(name):
    a, b = f"{name}.lora_A.weight", f"{name}.lora_B.weight"
    if a in source and b in source:
        used.update({a, b})
        return source[a], source[b]
    return None


def one(src, dst):
    found = pair(src)
    if found:
        out[f"{P}{dst}.lora_A.weight"], out[f"{P}{dst}.lora_B.weight"] = found[0].contiguous(), found[1].contiguous()


def fused(srcs, dst):
    found = [pair(s) for s in srcs]
    if all(found):
        out[f"{P}{dst}.lora_A.weight"] = torch.cat([a for a, _ in found], dim=0).contiguous()
        out[f"{P}{dst}.lora_B.weight"] = torch.block_diag(*[b.float() for _, b in found]).to(found[0][1].dtype).contiguous()


for n in range(100):
    d, t = f"double_blocks.{n}", f"transformer_blocks.{n}"
    fused([f"{t}.attn.to_{x}" for x in "qkv"], f"{d}.img_attn.qkv")
    fused([f"{t}.attn.add_{x}_proj" for x in "qkv"], f"{d}.txt_attn.qkv")
    one(f"{t}.attn.to_out.0", f"{d}.img_attn.proj"); one(f"{t}.attn.to_out", f"{d}.img_attn.proj")
    one(f"{t}.attn.to_add_out", f"{d}.txt_attn.proj")
    one(f"{t}.ff.linear_in", f"{d}.img_mlp.0"); one(f"{t}.ff.linear_out", f"{d}.img_mlp.2")
    one(f"{t}.ff_context.linear_in", f"{d}.txt_mlp.0"); one(f"{t}.ff_context.linear_out", f"{d}.txt_mlp.2")
    one(f"single_transformer_blocks.{n}.attn.to_qkv_mlp_proj", f"single_blocks.{n}.linear1")
    one(f"single_transformer_blocks.{n}.attn.to_out", f"single_blocks.{n}.linear2")
one("x_embedder", "img_in"); one("context_embedder", "txt_in"); one("proj_out", "final_layer.linear")
for kind in ("double_stream_modulation_img", "double_stream_modulation_txt", "single_stream_modulation"):
    one(f"{kind}.linear", f"{kind}.lin")
left = sorted(set(source) - used)
print(f"{len(source)} tensors in, {len(out)} out, {len(left)} not converted", left[:6])
save_file(out, sys.argv[2])
