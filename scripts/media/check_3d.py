"""Measure how much a 3D model looks like the picture it was made from, on the CPU.

    python -I check_3d.py --model <dinov3 model.onnx> <picture> <model.glb>

The picture is the object with transparency around it. The .glb is rendered from 36 angles
and each view is compared with the picture by the cosine similarity of their DINOv3
embeddings. Prints the best view's score, a number from -1 to 1.

Needs `onnxruntime`, `numpy` and `pillow`: the renderer is here, so no OpenGL and no GPU.
Reads the .glb files Inferix's 3D generators write: indexed triangles with a base colour
texture. Inferix runs this once for each model it checks.
"""

import argparse
import io
import json
import struct
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path

import numpy as np
import onnxruntime as ort
from PIL import Image

SIDE = 224
# How much of a compared picture its object fills.
FILL = 0.9
TILTS = (0.1, 0.4, 0.75)
TURNS = np.linspace(0, 2 * np.pi, 12, endpoint=False)
MEAN = np.array([0.485, 0.456, 0.406])
STD = np.array([0.229, 0.224, 0.225])

COMPONENTS = {5121: np.uint8, 5123: np.uint16, 5125: np.uint32, 5126: np.float32}
WIDTHS = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}


@dataclass
class Part:
    """One textured mesh, in the scene's coordinates."""

    positions: np.ndarray
    uvs: np.ndarray
    faces: np.ndarray
    texture: np.ndarray


class Glb:
    """The meshes of a binary glTF file."""

    def __init__(self, data: bytes) -> None:
        length = struct.unpack_from("<I", data, 12)[0]
        self.document = json.loads(data[20 : 20 + length])
        self.blob = data[28 + length :]

    def parts(self) -> list[Part]:
        scene = self.document["scenes"][self.document.get("scene", 0)]
        return [part for root in scene["nodes"] for part in self._below(root, np.eye(4))]

    def _below(self, index: int, parent: np.ndarray) -> Iterator[Part]:
        node = self.document["nodes"][index]
        placed = parent @ local_transform(node)
        if "mesh" in node:
            for primitive in self.document["meshes"][node["mesh"]]["primitives"]:
                yield self._part(primitive, placed)
        for child in node.get("children", []):
            yield from self._below(child, placed)

    def _part(self, primitive: dict, placed: np.ndarray) -> Part:
        attributes = primitive["attributes"]
        material = self.document["materials"][primitive["material"]]
        texture = material["pbrMetallicRoughness"]["baseColorTexture"]["index"]
        image = self.document["images"][self.document["textures"][texture]["source"]]
        with Image.open(io.BytesIO(self._view(image["bufferView"]))) as picture:
            pixels = np.asarray(picture.convert("RGB"))
        positions = self._accessor(attributes["POSITION"]) @ placed[:3, :3].T + placed[:3, 3]
        return Part(
            positions=positions,
            uvs=self._accessor(attributes["TEXCOORD_0"]),
            faces=self._accessor(primitive["indices"]).reshape(-1, 3),
            texture=pixels,
        )

    def _view(self, index: int) -> bytes:
        view = self.document["bufferViews"][index]
        start = view.get("byteOffset", 0)
        return self.blob[start : start + view["byteLength"]]

    def _accessor(self, index: int) -> np.ndarray:
        accessor = self.document["accessors"][index]
        view = self.document["bufferViews"][accessor["bufferView"]]
        kind = np.dtype(COMPONENTS[accessor["componentType"]])
        width = WIDTHS[accessor["type"]]
        stride = view.get("byteStride") or kind.itemsize * width
        return np.ndarray(
            (accessor["count"], width),
            kind,
            self._view(accessor["bufferView"]),
            accessor.get("byteOffset", 0),
            (stride, kind.itemsize),
        ).copy()


def local_transform(node: dict) -> np.ndarray:
    if "matrix" in node:
        return np.array(node["matrix"]).reshape(4, 4).T
    x, y, z, w = node.get("rotation", [0, 0, 0, 1])
    rotation = np.array(
        [
            [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
            [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
            [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
        ]
    )
    matrix = np.eye(4)
    matrix[:3, :3] = rotation * np.array(node.get("scale", [1, 1, 1]))
    matrix[:3, 3] = node.get("translation", [0, 0, 0])
    return matrix


class Canvas:
    """A small orthographic rasteriser with a depth buffer."""

    def __init__(self, size: int) -> None:
        self.size = size
        self.colours = np.full((size, size, 3), 255, np.uint8)
        self.depth = np.full((size, size), -np.inf)

    def draw(self, part: Part, points: np.ndarray) -> None:
        """Draw `part`, whose vertices are at `points`: x and y in pixels, z towards us."""
        corners = points[part.faces]
        flat = corners[:, :, :2]
        normal = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
        facing = np.abs(normal[:, 2]) / np.maximum(np.linalg.norm(normal, axis=1), 1e-12)
        light = 0.6 + 0.4 * facing
        low = np.clip(np.floor(flat.min(1)).astype(int), 0, self.size - 1)
        high = np.clip(np.ceil(flat.max(1)).astype(int), 0, self.size - 1)
        span = (high - low + 1).max(1)
        first, second = flat[:, 1] - flat[:, 0], flat[:, 2] - flat[:, 0]
        area = first[:, 0] * second[:, 1] - first[:, 1] * second[:, 0]
        visible = np.abs(area) > 1e-9
        # Triangles are grouped by the size of their box, so that a group is drawn at once.
        side = 1
        while True:
            fits = visible & (span <= side) & ((span > side // 2) if side > 1 else True)
            group = np.where(fits)[0]
            batches = max(1, len(group) * side * side // 2_000_000)
            for batch in np.array_split(group, batches) if len(group) else []:
                self._fill(part, points, batch, side, low, first, second, area, light)
            if side >= self.size:
                return
            side *= 2

    def _fill(self, part, points, batch, side, low, first, second, area, light) -> None:
        steps = np.arange(side)
        px = low[batch, 0, None, None] + steps[None, None, :]
        py = low[batch, 1, None, None] + steps[None, :, None]
        origin = points[part.faces[batch, 0], :2]
        dx = px + 0.5 - origin[:, 0, None, None]
        dy = py + 0.5 - origin[:, 1, None, None]
        whole = area[batch, None, None]
        u = (dx * second[batch, 1, None, None] - dy * second[batch, 0, None, None]) / whole
        v = (first[batch, 0, None, None] * dy - first[batch, 1, None, None] * dx) / whole
        inside = (u >= -1e-4) & (v >= -1e-4) & (u + v <= 1 + 1e-4)
        inside &= (px < self.size) & (py < self.size)
        hit, row, column = np.nonzero(inside)
        if not len(hit):
            return
        face = batch[hit]
        u, v = u[hit, row, column], v[hit, row, column]
        x, y = low[face, 0] + column, low[face, 1] + row
        a, b, c = part.faces[face].T
        z = points[a, 2] * (1 - u - v) + points[b, 2] * u + points[c, 2] * v
        # Nearest last, so that it is what remains where several land on one pixel.
        order = np.argsort(z, kind="stable")
        order = order[z[order] > self.depth[y[order], x[order]]]
        x, y, z, face, u, v = x[order], y[order], z[order], face[order], u[order], v[order]
        self.depth[y, x] = z
        a, b, c = part.faces[face].T
        uv = part.uvs[a] * (1 - u - v)[:, None] + part.uvs[b] * u[:, None] + part.uvs[c] * v[:, None]
        height, width = part.texture.shape[:2]
        texels = part.texture[
            np.clip((uv[:, 1] % 1 * height).astype(int), 0, height - 1),
            np.clip((uv[:, 0] % 1 * width).astype(int), 0, width - 1),
        ]
        self.colours[y, x] = (texels * light[face, None]).astype(np.uint8)


def view(parts: list[Part], turn: float, tilt: float) -> Image.Image:
    """The model on white, turned about its height and then tilted towards us."""
    c, s, ct, st = np.cos(turn), np.sin(turn), np.cos(tilt), np.sin(tilt)
    turning = np.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])
    rotation = np.array([[1, 0, 0], [0, ct, -st], [0, st, ct]]) @ turning
    turned = [part.positions @ rotation.T for part in parts]
    every = np.concatenate(turned)
    low, high = every.min(0), every.max(0)
    scale = FILL * SIDE / max(high[0] - low[0], high[1] - low[1])
    canvas = Canvas(SIDE)
    for part, positions in zip(parts, turned):
        points = (positions - (low + high) / 2) * scale
        points[:, 0] += SIDE / 2
        points[:, 1] = SIDE / 2 - points[:, 1]
        canvas.draw(part, points)
    return Image.fromarray(canvas.colours)


def framed(path: Path) -> Image.Image:
    """The picture's object on white, filling as much of the frame as a view does."""
    with Image.open(path) as source:
        picture = source.convert("RGBA")
    box = picture.getchannel("A").point(lambda a: 255 if a > 40 else 0).getbbox()
    if box is None:
        raise SystemExit("the picture is completely transparent")
    picture = picture.crop(box)
    k = FILL * SIDE / max(picture.size)
    size = (max(1, round(picture.width * k)), max(1, round(picture.height * k)))
    picture = picture.resize(size, Image.BILINEAR)
    square = Image.new("RGBA", (SIDE, SIDE), "white")
    square.alpha_composite(picture, ((SIDE - size[0]) // 2, (SIDE - size[1]) // 2))
    return square.convert("RGB")


def embedding(session: ort.InferenceSession, picture: Image.Image) -> np.ndarray:
    values = (np.asarray(picture, dtype=np.float32) / 255 - MEAN) / STD
    batch = values.transpose(2, 0, 1)[None].astype(np.float32)
    vector = session.run(["pooler_output"], {session.get_inputs()[0].name: batch})[0][0]
    return vector / np.linalg.norm(vector)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", required=True)
    parser.add_argument("picture", type=Path)
    parser.add_argument("glb", type=Path)
    args = parser.parse_args()

    session = ort.InferenceSession(args.model, providers=["CPUExecutionProvider"])
    reference = embedding(session, framed(args.picture))
    parts = Glb(args.glb.read_bytes()).parts()
    scores = (
        float(reference @ embedding(session, view(parts, turn, tilt)))
        for tilt in TILTS
        for turn in TURNS
    )
    print(json.dumps(max(scores)))


if __name__ == "__main__":
    main()
