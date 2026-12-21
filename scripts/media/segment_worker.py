"""Selects things in a picture with SAM 3, as a small HTTP server that keeps the model loaded.

    python -u segment_worker.py --weights <SAM 3 folder> --port <port>

It listens on this machine only. `GET /health` answers once the model is loaded. `POST /segment`
takes JSON and answers JSON:

    {"image": <base64 picture>, "prompt": {"name": "helmet"}
                                         | {"box": [x0, y0, x1, y1]}
                                         | {"points": [[x, y, 1], [x, y, 0], ...]},
     "max_instances": 8, "threshold": 0.5}
    -> {"width": W, "height": H, "masks": [{"score": 0.93, "png": <base64 grey PNG>}, ...]}

The masks are the size of the picture as it is stored (EXIF orientation is not applied), white
where the object is, best first. A name gives every instance above the threshold; a box or points
give three candidates, from the part to the whole. It only makes masks, never pixels. Nothing
leaves the machine (offline).

Needs `torch`, `transformers` with SAM 3, `numpy` and `pillow`; the model runs in half
precision on the GPU.
"""

import argparse
import base64
import io
import json
import os
import sys
from http.server import BaseHTTPRequestHandler, HTTPServer

os.environ.setdefault("HF_HUB_OFFLINE", "1")
os.environ.setdefault("TRANSFORMERS_OFFLINE", "1")

CANDIDATES = 3


def decode_image(text: str):
    """The picture in `text` (base64), as RGB, in its stored orientation."""
    from PIL import Image

    try:
        return Image.open(io.BytesIO(base64.b64decode(text))).convert("RGB")
    except Exception as error:
        raise ValueError(f"image could not be read: {error}") from error


def encode_mask(mask) -> str:
    """A boolean array as a base64 grey PNG, white where it is true."""
    import numpy
    from PIL import Image

    out = io.BytesIO()
    Image.fromarray((numpy.asarray(mask, dtype=bool) * 255).astype(numpy.uint8), mode="L").save(out, format="PNG")
    return base64.b64encode(out.getvalue()).decode("ascii")


def read_prompt(prompt) -> tuple[str, object]:
    """`("name", text)`, `("box", [x0, y0, x1, y1])` or `("points", [(x, y, label), ...])`."""
    if not isinstance(prompt, dict) or len(prompt) != 1:
        raise ValueError("prompt must hold exactly one of name, box or points")
    (kind, value), = prompt.items()
    if kind == "name":
        if not isinstance(value, str) or not value.strip():
            raise ValueError("name must be text")
        return kind, value.strip()
    if kind == "box":
        if not (isinstance(value, list) and len(value) == 4 and all(isinstance(n, (int, float)) for n in value)):
            raise ValueError("box must be four numbers")
        if not (value[0] < value[2] and value[1] < value[3]):
            raise ValueError("box must have x0 < x1 and y0 < y1")
        return kind, [float(n) for n in value]
    if kind == "points":
        ok = isinstance(value, list) and value and all(
            isinstance(p, list) and len(p) == 3 and all(isinstance(n, (int, float)) for n in p) and p[2] in (0, 1)
            for p in value
        )
        if not ok:
            raise ValueError("points must be a list of [x, y, 0 or 1]")
        if not any(p[2] == 1 for p in value):
            raise ValueError("points needs at least one point on the object")
        return kind, [(float(p[0]), float(p[1]), int(p[2])) for p in value]
    raise ValueError(f"unknown prompt {kind!r}")


def best_first(items):
    """`(score, mask)` pairs, highest score first."""
    return sorted(items, key=lambda item: -item[0])


class Segmenter:
    """SAM 3 on the GPU. The model for names loads with the worker, the one for clicks and
    boxes on first use."""

    def __init__(self, weights: str):
        import torch
        from transformers import Sam3Model, Sam3Processor

        self.torch = torch
        self.weights = weights
        self.device = "cuda" if torch.cuda.is_available() else "cpu"
        print(f"loading SAM 3 on {self.device}", flush=True)
        self.processor = Sam3Processor.from_pretrained(weights)
        self.model = self._ready(Sam3Model.from_pretrained(weights))
        self.tracker = None
        self.tracker_processor = None

    def _ready(self, model):
        model = model.to(self.device).eval()
        return model.half() if self.device == "cuda" else model

    def _half(self, inputs):
        if self.device == "cuda":
            for key, value in list(inputs.items()):
                if self.torch.is_tensor(value) and value.is_floating_point():
                    inputs[key] = value.half()
        return inputs

    def by_name(self, image, name: str, max_instances: int, threshold: float):
        width, height = image.size
        inputs = self._half(self.processor(images=image, text=name, return_tensors="pt").to(self.device))
        with self.torch.no_grad():
            output = self.model(**inputs)
        result = self.processor.post_process_instance_segmentation(
            output, threshold=threshold, mask_threshold=0.5, target_sizes=[[height, width]]
        )[0]
        if not len(result["masks"]):
            return []
        masks = result["masks"].cpu().numpy().astype(bool)
        scores = result["scores"].float().cpu().numpy().tolist()
        return best_first(zip(scores, masks))[:max_instances]

    def _tracker(self):
        if self.tracker is None:
            from transformers import Sam3TrackerModel, Sam3TrackerProcessor

            print("loading the SAM 3 tracker (clicks and boxes)", flush=True)
            self.tracker_processor = Sam3TrackerProcessor.from_pretrained(self.weights)
            self.tracker = self._ready(Sam3TrackerModel.from_pretrained(self.weights))
        return self.tracker, self.tracker_processor

    def _candidates(self, image, **prompt):
        model, processor = self._tracker()
        inputs = processor(images=image, return_tensors="pt", **prompt).to(self.device)
        inputs["pixel_values"] = inputs["pixel_values"].half() if self.device == "cuda" else inputs["pixel_values"]
        with self.torch.no_grad():
            output = model(**inputs, multimask_output=True)
        masks = processor.post_process_masks(output.pred_masks.float().cpu(), inputs["original_sizes"])[0][0]
        scores = output.iou_scores.float().cpu().numpy().reshape(-1).tolist()
        return best_first(zip(scores[:CANDIDATES], masks.numpy().astype(bool)[:CANDIDATES]))

    def by_box(self, image, box):
        return self._candidates(image, input_boxes=[[box]])

    def by_points(self, image, points):
        coordinates = [[x, y] for x, y, _ in points]
        labels = [label for _, _, label in points]
        return self._candidates(image, input_points=[[coordinates]], input_labels=[[labels]])

    def segment(self, request: dict) -> dict:
        image = decode_image(request.get("image", ""))
        kind, value = read_prompt(request.get("prompt"))
        if kind == "name":
            found = self.by_name(image, value, int(request.get("max_instances", 8)), float(request.get("threshold", 0.5)))
        elif kind == "box":
            found = self.by_box(image, value)
        else:
            found = self.by_points(image, value)
        width, height = image.size
        return {
            "width": width,
            "height": height,
            "masks": [{"score": round(float(score), 4), "png": encode_mask(mask)} for score, mask in found],
        }


def serve(segmenter: Segmenter, port: int) -> None:
    class Handler(BaseHTTPRequestHandler):
        def _send(self, status: int, body: dict) -> None:
            data = json.dumps(body).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self):
            if self.path == "/health":
                self._send(200, {"status": "ok"})
            else:
                self._send(404, {"error": "not found"})

        def do_POST(self):
            if self.path != "/segment":
                return self._send(404, {"error": "not found"})
            try:
                length = int(self.headers.get("Content-Length", "0"))
                self._send(200, segmenter.segment(json.loads(self.rfile.read(length))))
            except ValueError as error:
                self._send(400, {"error": str(error)})
            except Exception as error:  # the server stays up for the next request
                print(f"segment failed: {error!r}", file=sys.stderr, flush=True)
                self._send(500, {"error": str(error)})

        def log_message(self, *args):  # the server's own log has the request lines
            pass

    print(f"segmentation worker listening on 127.0.0.1:{port}", flush=True)
    HTTPServer(("127.0.0.1", port), Handler).serve_forever()


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--weights", required=True, help="the SAM 3 folder (Hugging Face layout)")
    parser.add_argument("--port", type=int, required=True)
    args = parser.parse_args()
    serve(Segmenter(args.weights), args.port)


if __name__ == "__main__":
    main()
