"""Make a textured 3D model from one picture, with TripoSR.

    python image_to_3d.py --code <TripoSR checkout> --model <folder> --image in.png --out out.glb

The picture is a PNG with transparency around the object. The model folder holds TripoSR's
`model.ckpt` and `config.yaml`, and `dino-config.json` (the `config.json` of
facebook/dino-vitb16). Nothing is downloaded. The result is a .glb for a Y-up engine such as
Godot: standing on the ground, centred, facing +Z.

Needs torch with CUDA, `transformers` 4.35, omegaconf, einops, trimesh, PyMCubes, xatlas,
moderngl, fast-simplification and Pillow. Inferix runs this once for each model it makes.
"""

import argparse
import os
import sys
import types
from pathlib import Path

os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["HF_HUB_DISABLE_IMPLICIT_TOKEN"] = "1"

import mcubes
import numpy as np
import torch
import trimesh
from PIL import Image

# How much of the model's input picture the object fills, as TripoSR was trained.
FILL = 0.85
GREY = (127, 127, 127, 255)


def marching_cubes(volume: torch.Tensor, level: float) -> tuple[torch.Tensor, torch.Tensor]:
    """What TripoSR uses `torchmcubes` for, without a CUDA extension to compile."""
    vertices, faces = mcubes.marching_cubes(volume.detach().cpu().numpy(), level)
    return (
        torch.from_numpy(vertices[:, [2, 1, 0]].astype(np.float32)),
        torch.from_numpy(faces.astype(np.int64)),
    )


def load_model(code: Path, folder: Path):
    shim = types.ModuleType("torchmcubes")
    shim.marching_cubes = marching_cubes
    sys.modules["torchmcubes"] = shim
    sys.modules["rembg"] = types.ModuleType("rembg")  # imported by TripoSR, not used here
    sys.path.insert(0, str(code))
    from tsr.models.tokenizers import image as tokenizer
    from tsr.system import TSR

    tokenizer.hf_hub_download = lambda **_: str(folder / "dino-config.json")
    model = TSR.from_pretrained(str(folder), config_name="config.yaml", weight_name="model.ckpt")
    model.renderer.set_chunk_size(8192)
    return model.to("cuda")


def framed(path: Path) -> Image.Image:
    """The object, centred on grey in a square, as the model expects it."""
    picture = Image.open(path).convert("RGBA")
    box = picture.getchannel("A").point(lambda a: 255 if a > 40 else 0).getbbox()
    if box is None:
        raise SystemExit("the picture is completely transparent")
    picture = picture.crop(box)
    side = int(max(picture.size) / FILL)
    square = Image.new("RGBA", (side, side), GREY)
    square.alpha_composite(picture, ((side - picture.width) // 2, (side - picture.height) // 2))
    return square.convert("RGB").resize((512, 512), Image.LANCZOS)


def without_fragments(mesh: trimesh.Trimesh) -> trimesh.Trimesh:
    """The mesh without the small loose pieces the model sometimes leaves in the air."""
    pieces = mesh.split(only_watertight=False)
    if len(pieces) < 2:
        return mesh
    largest = max(len(piece.faces) for piece in pieces)
    kept = [piece for piece in pieces if len(piece.faces) >= largest * 0.02]
    return trimesh.util.concatenate(kept)


def simplified(mesh: trimesh.Trimesh, triangles: int) -> trimesh.Trimesh:
    if len(mesh.faces) <= triangles:
        return mesh
    return mesh.simplify_quadric_decimation(face_count=triangles)


def textured(mesh: trimesh.Trimesh, model, scene_code, size: int) -> trimesh.Trimesh:
    """`mesh` unwrapped, with the model's colours baked into a texture of `size` pixels."""
    from tsr.bake_texture import make_atlas, rasterize_position_atlas

    padding = round(max(2, size / 256))
    atlas = make_atlas(mesh, size, padding)
    positions = rasterize_position_atlas(
        mesh, atlas["vmapping"], atlas["indices"], atlas["uvs"], size, padding
    ).reshape(-1, 4)
    used = positions[:, 3] > 0
    points = torch.from_numpy(positions[used, :3].copy()).to("cuda")
    with torch.no_grad():
        colours = model.renderer.query_triplane(model.decoder, points, scene_code)["color"]
    pixels = np.full((size * size, 3), 127, np.uint8)
    pixels[used] = (colours.clamp(0, 1).cpu().numpy() * 255).round().astype(np.uint8)
    image = Image.fromarray(pixels.reshape(size, size, 3)).transpose(Image.FLIP_TOP_BOTTOM)
    material = trimesh.visual.material.PBRMaterial(
        baseColorTexture=image, metallicFactor=0.0, roughnessFactor=1.0
    )
    return trimesh.Trimesh(
        vertices=mesh.vertices[atlas["vmapping"]],
        faces=atlas["indices"],
        vertex_normals=mesh.vertex_normals[atlas["vmapping"]],
        visual=trimesh.visual.TextureVisuals(uv=atlas["uvs"], material=material),
        process=False,
    )


def stand_up(mesh: trimesh.Trimesh, height: float) -> None:
    """Turn TripoSR's Z-up, X-facing mesh Y-up and Z-facing, on the ground, `height` tall."""
    turn = np.eye(4)
    turn[:3, :3] = [[0, 1, 0], [0, 0, 1], [1, 0, 0]]
    mesh.apply_transform(turn)
    low, high = mesh.bounds
    mesh.apply_translation([-(low[0] + high[0]) / 2, -low[1], -(low[2] + high[2]) / 2])
    mesh.apply_scale(height / max(high[1] - low[1], 1e-6))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--code", type=Path, required=True)
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--triangles", type=int, default=15000)
    parser.add_argument("--resolution", type=int, default=256)
    parser.add_argument("--threshold", type=float, default=25.0)
    parser.add_argument("--texture", type=int, default=1024, help="0 colours the vertices")
    parser.add_argument("--height", type=float, default=1.0, help="height in metres")
    args = parser.parse_args()

    picture = framed(args.image)
    model = load_model(args.code, args.model)
    with torch.no_grad():
        codes = model([picture], device="cuda")
        mesh = model.extract_mesh(codes, False, resolution=args.resolution, threshold=args.threshold)[0]
    if len(mesh.faces) == 0:
        raise SystemExit("no surface was found; try a lower threshold")
    mesh = simplified(without_fragments(mesh), args.triangles)
    if args.texture:
        mesh = textured(mesh, model, codes[0], args.texture)
    else:
        points = torch.from_numpy(mesh.vertices.astype(np.float32)).to("cuda")
        with torch.no_grad():
            colours = model.renderer.query_triplane(model.decoder, points, codes[0])["color"]
        mesh.visual.vertex_colors = (colours.clamp(0, 1).cpu().numpy() * 255).astype(np.uint8)
    stand_up(mesh, args.height)
    mesh.export(args.out, file_type="glb")


if __name__ == "__main__":
    main()
