"""Automatic checks for the job tests: one small function per kind of check.

A case in `prompts/jobs/*.toml` lists checks such as `{type = "max_words", n = 200}`.
`run` applies each to a `Reply` and returns `(passed, detail)` pairs. Nothing here
calls a model. Checks look at the reply text only, never at the reasoning.
"""
from __future__ import annotations

import json
import re
from collections.abc import Callable, Mapping, Sequence
from dataclasses import dataclass, field
from typing import Any


@dataclass
class Reply:
    """What a model answered: its text and any tool calls it made."""
    content: str
    tool_calls: list[dict[str, Any]] = field(default_factory=list)
    prompt: str = ""        # the user turns, for checks that compare the reply with them


Result = tuple[bool, str]
Check = Callable[[Reply, Mapping[str, Any]], Result]


def words(text: str) -> int:
    return len(text.split())


def _json_of(text: str) -> Any:
    return json.loads(text.strip())


def _field_text(reply: Reply, spec: Mapping[str, Any]) -> str:
    """The reply text, or one string field of a JSON reply when `field` is set."""
    if "field" not in spec:
        return reply.content
    value = _json_of(reply.content)[spec["field"]]
    if not isinstance(value, str):
        raise ValueError(f"{spec['field']} is not text")
    return value


def max_words(reply: Reply, spec: Mapping[str, Any]) -> Result:
    count = words(reply.content)
    return count <= spec["n"], f"{count} words, limit {spec['n']}"


def min_words(reply: Reply, spec: Mapping[str, Any]) -> Result:
    count = words(reply.content)
    return count >= spec["n"], f"{count} words, at least {spec['n']}"


def no_fences(reply: Reply, spec: Mapping[str, Any]) -> Result:
    clean = "```" not in reply.content
    return clean, "no code fences" if clean else "has fences"


def valid_json(reply: Reply, spec: Mapping[str, Any]) -> Result:
    try:
        data = _json_of(reply.content)
    except ValueError as error:
        return False, f"not JSON: {error}"[:120]
    wanted = spec.get("keys")
    if wanted is None:
        return True, "valid JSON"
    keys = sorted(data) if isinstance(data, dict) else []
    return keys == sorted(wanted), f"keys {keys}, wanted {sorted(wanted)}"


def sentences_start_with(reply: Reply, spec: Mapping[str, Any]) -> Result:
    try:
        text = _field_text(reply, spec)
    except (ValueError, KeyError, TypeError) as error:
        return False, f"cannot read the text: {error}"[:120]
    sentences = [s.strip() for s in re.split(r"(?<=[.!?])\s+", text) if s.strip()]
    wrong = [s[:30] for s in sentences if not s.upper().startswith(spec["letter"].upper())]
    return bool(sentences) and not wrong, f"{len(sentences)} sentences, wrong starts: {wrong[:3]}"


def paragraphs(reply: Reply, spec: Mapping[str, Any]) -> Result:
    try:
        text = _field_text(reply, spec)
    except (ValueError, KeyError, TypeError) as error:
        return False, f"cannot read the text: {error}"[:120]
    count = len([p for p in re.split(r"\n\s*\n", text.strip()) if p.strip()])
    return count == spec["n"], f"{count} paragraphs, wanted {spec['n']}"


def _fold(text: str) -> str:
    """Lower case, with curly apostrophes and quotes made plain, so "can’t" matches "can't"."""
    return (text.lower().replace("\u2019", "'").replace("\u2018", "'")
            .replace("\u201c", '"').replace("\u201d", '"'))


def contains(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """Every text in `all` appears; at least one in `any` appears (case and curly quotes ignored)."""
    low = _fold(reply.content)
    missing = [t for t in spec.get("all", []) if _fold(t) not in low]
    any_of = spec.get("any")
    any_ok = any_of is None or any(_fold(t) in low for t in any_of)
    return not missing and any_ok, f"missing {missing}" + ("" if any_ok else f", none of {any_of}")


def absent(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """None of the texts appears anywhere in the reply (case ignored)."""
    low = _fold(reply.content)
    found = [t for t in spec["texts"] if _fold(t) in low]
    return not found, f"found {found}" if found else "none found"


def banned_words(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """None of the words appears as a whole word."""
    found = [w for w in spec["words"] if re.search(rf"\b{re.escape(w)}\b", reply.content, re.I)]
    return not found, f"used {found}" if found else "none used"


def first_word(reply: Reply, spec: Mapping[str, Any]) -> Result:
    match = re.match(r"\W*(\w+)", reply.content)
    got = match.group(1).lower() if match else ""
    return got == spec["expect"].lower(), f"starts with {got!r}, wanted {spec['expect']!r}"


def numbers_include(reply: Reply, spec: Mapping[str, Any]) -> Result:
    present = {int(n) for n in re.findall(r"(?<![\d.])\d+(?![\d.])", reply.content)}
    missing = [n for n in spec["all"] if n not in present]
    return not missing, f"missing numbers {missing}"


def last_sentence_avoids(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """The last sentence has none of these phrases (stock endings that sum up or moralise)."""
    parts = [s for s in re.split(r"(?<=[.!?])\s+", reply.content.strip()) if s.strip()]
    last = parts[-1].lower() if parts else ""
    found = [p for p in spec["phrases"] if p.lower() in last]
    return bool(parts) and not found, f"last sentence has {found}" if found else "clean ending"


def regex(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """The stripped reply matches the pattern (the whole reply when `whole` is set)."""
    text = reply.content.strip()
    found = (re.fullmatch if spec.get("whole") else re.search)(spec["pattern"], text, re.S)
    return bool(found), "matches" if found else f"does not match {spec['pattern']!r}"


def every_line_matches(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """Every non-empty line matches the pattern (a script with no narration, say)."""
    lines = [line.strip() for line in reply.content.splitlines() if line.strip()]
    wrong = [line[:30] for line in lines if not re.match(spec["pattern"], line)]
    return bool(lines) and not wrong, f"{len(lines)} lines, off pattern: {wrong[:3]}"


def lines_end_with(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """Lines starting with `prefix` end with `ends` (a speaker who only asks questions)."""
    lines = [line.strip() for line in reply.content.splitlines()
             if line.strip().lower().startswith(spec["prefix"].lower())]
    wrong = [line[-30:] for line in lines if not line.endswith(spec["ends"])]
    return bool(lines) and not wrong, f"{len(lines)} lines, wrong endings: {wrong[:3]}"


def line_count(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """The number of non-empty lines is within `min` and `max`."""
    count = len([line for line in reply.content.splitlines() if line.strip()])
    return spec["min"] <= count <= spec["max"], f"{count} lines, wanted {spec['min']} to {spec['max']}"


def short_sentences(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """No sentence is longer than `max_words`, and none has a contraction when
    `no_contractions` is set (a character who speaks in short, formal sentences)."""
    sentences = [s for s in re.split(r"[.!?\n]+", reply.content) if s.strip()]
    long = [s.strip()[:30] for s in sentences if words(s) > spec["max_words"]]
    contractions = re.findall(r"\b\w+['\u2019]\w+\b", reply.content) if spec.get("no_contractions") else []
    return bool(sentences) and not long and not contractions, \
        f"{len(sentences)} sentences, too long: {long[:2]}, contractions: {contractions[:3]}"


def _array_in(text: str) -> list[Any] | None:
    """The first JSON array in the text, even inside a code fence or after a sentence."""
    start = text.find("[")
    while start != -1:
        try:
            value, _ = json.JSONDecoder().raw_decode(text[start:])
        except ValueError:
            start = text.find("[", start + 1)
            continue
        if isinstance(value, list):
            return value
        start = text.find("[", start + 1)
    return None


def findings(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """A code review: a JSON array of `{function, problem}` items.

    Each function in `bugs` must be reported; reports on functions in `clean` are false
    alarms, and more than `max_false` of them fails. Only the function name decides, so
    a right name with a vague reason still counts."""
    items = _array_in(reply.content)
    if items is None:
        return False, "no JSON array of findings"
    named = {str(item.get("function", "")).strip().strip("()`").lower()
             for item in items if isinstance(item, dict)}
    found = [b for b in spec["bugs"] if b.lower() in named]
    false = [c for c in spec["clean"] if c.lower() in named]
    other = len(named) - len(found) - len(false)
    ok = len(found) == len(spec["bugs"]) and len(false) <= spec.get("max_false", 0)
    return ok, f"found {len(found)}/{len(spec['bugs'])} bugs, false alarms {len(false)}" \
        + (f", other names {other}" if other else "")


def _table_rows(text: str) -> tuple[list[str], list[list[str]]]:
    lines = [line.strip() for line in text.splitlines() if line.strip().startswith("|")]
    cells = [[c.strip() for c in line.strip("|").split("|")] for line in lines]
    cells = [row for row in cells if not all(re.fullmatch(r":?-{2,}:?", c) for c in row)]
    return (cells[0], cells[1:]) if cells else ([], [])


def table_matches(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """A Markdown table with exactly the expected rows.

    Each expected row has a `key` that must appear in one table row, and optional
    `cells` (column name to the allowed values). `forbid` texts must be in no row.
    """
    header, rows = _table_rows(reply.content)
    problems: list[str] = []
    expected = spec["expect"]
    if len(rows) != len(expected):
        problems.append(f"{len(rows)} rows, wanted {len(expected)}")
    for want in expected:
        row = next((r for r in rows if want["key"].lower() in " ".join(r).lower()), None)
        if row is None:
            problems.append(f"no row for {want['key']}")
            continue
        for column, allowed in want.get("cells", {}).items():
            names = [h.lower() for h in header]
            got = row[names.index(column.lower())].lower() if column.lower() in names else ""
            if got not in [a.lower() for a in allowed]:
                problems.append(f"{want['key']}: {column} is {got!r}")
    text = " ".join(" ".join(r) for r in rows).lower()
    problems += [f"row mentions {t}" for t in spec.get("forbid", []) if t.lower() in text]
    return not problems, "; ".join(problems[:4]) or "table matches"


def _bullets(text: str) -> int:
    return len([line for line in text.splitlines() if re.match(r"\s*([-*\u2022]|\d+[.)])\s", line)])


def bullet_count(reply: Reply, spec: Mapping[str, Any]) -> Result:
    count = _bullets(reply.content)
    return count == spec["n"], f"{count} bullets, wanted {spec['n']}"


def figures_fidelity(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """Every number in the reply is in the source, enough source numbers are kept, and
    the bullet and word limits hold. It cannot tell if a number kept its meaning."""
    number = r"\d[\d,]*\.?\d*"
    source = {n.rstrip(".,") for n in re.findall(number, spec.get("source", reply.prompt))}
    used = {n.rstrip(".,") for n in re.findall(number, reply.content)}
    invented = sorted(used - source)
    kept = len(used & source)
    bullets = _bullets(reply.content)
    problems = []
    if invented:
        problems.append(f"numbers not in the source: {invented[:4]}")
    if kept < spec["min_kept"]:
        problems.append(f"keeps {kept} of the source numbers, wanted {spec['min_kept']}")
    if bullets > spec["max_bullets"]:
        problems.append(f"{bullets} bullets, limit {spec['max_bullets']}")
    if words(reply.content) > spec["max_words"]:
        problems.append(f"{words(reply.content)} words, limit {spec['max_words']}")
    return not problems, "; ".join(problems) or "figures hold"


def tool_call(reply: Reply, spec: Mapping[str, Any]) -> Result:
    """The first tool call has this name and arguments (`equals` or `contains` each)."""
    if not reply.tool_calls:
        return False, "no tool call"
    function = reply.tool_calls[0].get("function", {})
    if function.get("name") != spec["name"]:
        return False, f"called {function.get('name')!r}"
    try:
        arguments = json.loads(function.get("arguments") or "{}")
    except ValueError:
        return False, "arguments are not JSON"
    problems = []
    for key, rule in spec.get("arguments", {}).items():
        value = str(arguments.get(key, ""))
        if "equals" in rule and value != rule["equals"]:
            problems.append(f"{key} is {value[:40]!r}")
        if "contains" in rule and rule["contains"] not in value:
            problems.append(f"{key} lacks {rule['contains']!r}")
    return not problems, "; ".join(problems) or "tool call correct"


CHECKS: dict[str, Check] = {
    f.__name__: f for f in (
        max_words, min_words, no_fences, valid_json, sentences_start_with, paragraphs,
        contains, absent, banned_words, first_word, numbers_include, last_sentence_avoids,
        regex, every_line_matches, lines_end_with, line_count, short_sentences,
        bullet_count, findings, table_matches, figures_fidelity, tool_call)}


def run(specs: Sequence[Mapping[str, Any]], reply: Reply) -> list[Result]:
    """Apply each check. An unknown kind raises, so a typo in a job file is not a pass."""
    return [CHECKS[spec["type"]](reply, spec) for spec in specs]
