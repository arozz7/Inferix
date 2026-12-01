import json
import pathlib


def base_args(path):
    text = pathlib.Path(path).read_text(encoding="utf-8", errors="ignore")
    line = next(l for l in text.splitlines() if "spawning llama-server subprocess" in l)
    return json.loads(line.split("args=", 1)[1].strip())
