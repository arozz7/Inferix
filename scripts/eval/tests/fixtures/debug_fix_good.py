import json, pathlib

def base_args(path):
    import re
    text = pathlib.Path(path).read_text(encoding="utf-8", errors="ignore")
    text = re.sub(r"\[[0-9;]*m", "", text)
    line = next(l for l in text.splitlines() if "spawning llama-server subprocess" in l)
    return json.loads(line.split("args=", 1)[1].strip())
