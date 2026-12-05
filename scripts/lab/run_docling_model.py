"""Run a Granite Docling model over the test pages and report time and text found.

Usage: python run_docling_model.py <hf repo> <pages folder> <output folder>

Needs `torch` and `transformers`. Writes one `.out.txt` (raw model output) per page and
`summary.json`. The check is simple: how many of the lines in each page's
`.expected.txt` appear in the output. A person still looks at the output.
"""

import json
import sys
import time
from pathlib import Path

import torch
from PIL import Image
from transformers import AutoModelForImageTextToText, AutoProcessor

PROMPT = "<doclang>"  # the V2 model cards' prompt for converting a whole page


def found_fraction(output: str, expected: list[str]) -> float:
    """Return the share of expected lines that appear in the output, ignoring spacing."""
    squash = lambda s: "".join(s.split())
    text = squash(output)
    hits = [line for line in expected if squash(line) in text]
    return len(hits) / len(expected) if expected else 1.0


def main(repo: str, pages: Path, out: Path) -> None:
    """Load the model once, read every page, write outputs and a summary."""
    out.mkdir(parents=True, exist_ok=True)
    start = time.time()
    processor = AutoProcessor.from_pretrained(repo)
    model = AutoModelForImageTextToText.from_pretrained(repo, torch_dtype=torch.bfloat16).to("cuda")
    load_secs = time.time() - start
    rows = []
    for png in sorted(pages.glob("*.png")):
        image = Image.open(png).convert("RGB")
        messages = [{"role": "user", "content": [{"type": "image"}, {"type": "text", "text": PROMPT}]}]
        prompt = processor.apply_chat_template(messages, add_generation_prompt=True)
        inputs = processor(text=prompt, images=[image], return_tensors="pt").to("cuda")
        t0 = time.time()
        with torch.no_grad():
            ids = model.generate(**inputs, max_new_tokens=16384, do_sample=False)
        secs = time.time() - t0
        new = ids[:, inputs["input_ids"].shape[1]:]
        text = processor.batch_decode(new, skip_special_tokens=False)[0]
        (out / f"{png.stem}.out.txt").write_text(text, encoding="utf-8")
        expected = (pages / f"{png.stem}.expected.txt").read_text(encoding="utf-8").splitlines()
        rows.append({"page": png.stem, "seconds": round(secs, 2), "new_tokens": int(new.shape[1]),
                     "expected_found": round(found_fraction(text, expected), 2)})
        print(rows[-1], flush=True)
    summary = {"repo": repo, "load_seconds": round(load_secs, 1),
               "peak_gpu_gb": round(torch.cuda.max_memory_allocated() / 2**30, 2), "pages": rows}
    (out / "summary.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")
    print(json.dumps({k: v for k, v in summary.items() if k != "pages"}))


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    main(sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3]))
