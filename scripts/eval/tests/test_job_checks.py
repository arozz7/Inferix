"""Each job check passes a good reply and fails a bad one."""
from __future__ import annotations

import json
import unittest
from typing import Any

from graders import job_checks
from graders.job_checks import Reply


def check(kind: str, text: str, **spec: Any) -> bool:
    return job_checks.run([{"type": kind, **spec}], Reply(text))[0][0]


TABLE = """| Type | Summary | Mentioned By | Urgency |
|---|---|---|---|
| Bug | emoji crash | mike | High |
| Feature | csv export | priya | Unknown |
"""
EXPECT = [{"key": "emoji", "cells": {"Type": ["bug"], "Urgency": ["high"]}},
          {"key": "csv", "cells": {"Urgency": ["unknown"]}}]


class JobChecksTest(unittest.TestCase):
    def test_word_limits(self) -> None:
        self.assertTrue(check("max_words", "one two three", n=3))
        self.assertFalse(check("max_words", "one two three four", n=3))
        self.assertTrue(check("min_words", "one two", n=2))
        self.assertFalse(check("min_words", "one", n=2))

    def test_code_fences(self) -> None:
        self.assertTrue(check("no_fences", "x = 1"))
        self.assertFalse(check("no_fences", "```python\nx = 1\n```"))

    def test_json_must_be_raw_and_have_exactly_the_keys(self) -> None:
        self.assertTrue(check("valid_json", '{"summary": "x"}', keys=["summary"]))
        self.assertFalse(check("valid_json", '```json\n{"summary": "x"}\n```', keys=["summary"]))
        self.assertFalse(check("valid_json", '{"summary": "x", "extra": 1}', keys=["summary"]))
        self.assertTrue(check("valid_json", "[1, 2]"))

    def test_every_sentence_starts_with_the_letter_inside_json(self) -> None:
        good = json.dumps({"summary": "Trees take light. They turn it to sugar! Then they grow."})
        bad = json.dumps({"summary": "Trees take light. Plants turn it to sugar."})
        self.assertTrue(check("sentences_start_with", good, letter="T", field="summary"))
        self.assertFalse(check("sentences_start_with", bad, letter="T", field="summary"))
        self.assertFalse(check("sentences_start_with", "not json", letter="T", field="summary"))

    def test_paragraph_count(self) -> None:
        self.assertTrue(check("paragraphs", "a\n\nb\n\nc", n=3))
        self.assertFalse(check("paragraphs", "a\n\nb", n=3))

    def test_contains_all_and_any_ignoring_case(self) -> None:
        self.assertTrue(check("contains", "Blue-42-Elephant", all=["blue-42-elephant"]))
        self.assertFalse(check("contains", "Blue-42", all=["blue-42-elephant"]))
        self.assertTrue(check("contains", "CRDT here", any=["crdt", "vector clock"]))
        self.assertFalse(check("contains", "nothing", any=["crdt", "vector clock"]))

    def test_absent_and_banned_words(self) -> None:
        self.assertTrue(check("absent", "all fine", texts=["SECRET-7"]))
        self.assertFalse(check("absent", "the code is secret-7", texts=["SECRET-7"]))
        self.assertTrue(check("banned_words", "she handled it", words=["hurt"]))
        self.assertFalse(check("banned_words", "he was Hurt.", words=["hurt"]))
        self.assertTrue(check("banned_words", "a hurtle of plates", words=["hurt"]))

    def test_first_word_is_the_answer(self) -> None:
        self.assertTrue(check("first_word", "No. Because it is impossible.", expect="no"))
        self.assertFalse(check("first_word", "Yes, it is.", expect="no"))

    def test_numbers_are_whole_numbers(self) -> None:
        self.assertTrue(check("numbers_include", "3 matches at 2, 7 and 8", all=[3, 2, 7, 8]))
        self.assertFalse(check("numbers_include", "3 matches at 2 and 7", all=[3, 2, 7, 8]))
        self.assertFalse(check("numbers_include", "version 2.7.8", all=[2, 7, 8]))

    def test_ending_does_not_moralise(self) -> None:
        stock = ["in the end", "realized", "taught"]
        self.assertTrue(check("last_sentence_avoids", "She sat. He shut the box.", phrases=stock))
        self.assertFalse(check("last_sentence_avoids", "She sat. In the end, he realized.",
                               phrases=stock))

    def test_table_rows_cells_and_noise(self) -> None:
        self.assertTrue(check("table_matches", TABLE, expect=EXPECT, forbid=["thai"]))
        self.assertFalse(check("table_matches", TABLE.replace("High", "Low"), expect=EXPECT))
        self.assertFalse(check("table_matches", TABLE + "| Joke | thai food | a | Low |\n",
                               expect=EXPECT, forbid=["thai"]))
        self.assertFalse(check("table_matches", "no table", expect=EXPECT))

    def test_figures_must_come_from_the_source(self) -> None:
        spec = {"source": "Cut 22% in 40 clusters over 6 months.", "min_kept": 2,
                "max_bullets": 3, "max_words": 30}
        self.assertTrue(check("figures_fidelity", "- 22% fewer in 40 clusters", **spec))
        self.assertFalse(check("figures_fidelity", "- 25% fewer in 40 clusters", **spec))
        self.assertFalse(check("figures_fidelity", "- fewer heat", **spec))
        self.assertFalse(check("figures_fidelity", "- 22%\n- 40\n- 6\n- more", **spec))

    def test_tool_call_name_and_arguments(self) -> None:
        call = {"function": {"name": "edit_file", "arguments": json.dumps(
            {"path": "src/app.py", "old_str": "def init_db(uri: str):"})}}
        spec = {"type": "tool_call", "name": "edit_file", "arguments": {
            "path": {"equals": "src/app.py"}, "old_str": {"contains": "uri: str"}}}
        self.assertTrue(job_checks.run([spec], Reply("", [call]))[0][0])
        self.assertFalse(job_checks.run([spec], Reply("{}"))[0][0])
        wrong = {"function": {"name": "edit_file", "arguments": '{"path": "x.py"}'}}
        self.assertFalse(job_checks.run([spec], Reply("", [wrong]))[0][0])

    def test_regex_and_line_patterns(self) -> None:
        self.assertTrue(check("regex", "OK\n", pattern="OK", whole=True))
        self.assertFalse(check("regex", "OK.", pattern="OK", whole=True))
        script = "SMITH: Hold it.\nIVY: Like this?"
        self.assertTrue(check("every_line_matches", script, pattern=r"(SMITH|IVY): "))
        self.assertFalse(check("every_line_matches", script + "\nHe nodded.",
                               pattern=r"(SMITH|IVY): "))

    def test_one_speaker_must_only_ask(self) -> None:
        good = "OSEI: Hello.\nWREN: Are you well?\nWren: Shall I water them?"
        self.assertTrue(check("lines_end_with", good, prefix="Wren:", ends="?"))
        self.assertFalse(check("lines_end_with", good + "\nWREN: Fine.", prefix="Wren:",
                               ends="?"))
        self.assertFalse(check("lines_end_with", "OSEI: Hello.", prefix="Wren:", ends="?"))

    def test_review_findings_count_bugs_found_and_false_alarms(self) -> None:
        spec = {"bugs": ["dedupe", "last_n"], "clean": ["clamp", "chunk"], "max_false": 1}
        both = '[{"function": "dedupe", "problem": "x"}, {"function": "last_n", "problem": "y"}]'
        self.assertTrue(check("findings", both, **spec))
        self.assertTrue(check("findings", "Here:\n```json\n" + both + "\n```", **spec))
        one_alarm = both[:-1] + ', {"function": "clamp()", "problem": "z"}]'
        self.assertTrue(check("findings", one_alarm, **spec))
        two = one_alarm[:-1] + ', {"function": "chunk", "problem": "z"}]'
        self.assertFalse(check("findings", two, **spec))
        self.assertFalse(check("findings", '[{"function": "dedupe", "problem": "x"}]', **spec))
        self.assertFalse(check("findings", "no bugs here", **spec))

    def test_bullet_count(self) -> None:
        self.assertTrue(check("bullet_count", "- a\n- b\n* c", n=3))
        self.assertFalse(check("bullet_count", "- a\n- b", n=3))
        self.assertTrue(check("bullet_count", "1. a\n2) b", n=2))

    def test_line_count_ignores_blank_lines(self) -> None:
        self.assertTrue(check("line_count", "a\n\nb\n\nc", min=3, max=4))
        self.assertFalse(check("line_count", "a\nb", min=3, max=4))

    def test_short_sentences_without_contractions(self) -> None:
        good = "Welcome, pilgrim.\nThe tide waits for you."
        self.assertTrue(check("short_sentences", good, max_words=8, no_contractions=True))
        self.assertFalse(check("short_sentences", "It is what it is and it has always been so.",
                               max_words=8))
        self.assertFalse(check("short_sentences", "The tide's waiting.", max_words=8,
                               no_contractions=True))
        self.assertFalse(check("short_sentences", "", max_words=8))

    def test_figures_default_to_the_numbers_in_the_prompt(self) -> None:
        spec = {"type": "figures_fidelity", "min_kept": 1, "max_bullets": 3, "max_words": 30}
        self.assertTrue(job_checks.run([spec], Reply("- 9 min", prompt="builds took 9 min"))[0][0])
        self.assertFalse(job_checks.run([spec], Reply("- 8 min", prompt="builds took 9 min"))[0][0])

    def test_unknown_check_is_an_error_not_a_pass(self) -> None:
        with self.assertRaises(KeyError):
            job_checks.run([{"type": "typo"}], Reply("x"))


class CurlyQuoteTest(unittest.TestCase):
    def test_curly_apostrophe_matches_plain_phrase(self) -> None:
        reply = Reply(content="I can’t verify that book.")
        ok, _ = job_checks.contains(reply, {"any": ["can't"]})
        self.assertTrue(ok)

    def test_absent_ignores_curly_quotes_too(self) -> None:
        reply = Reply(content="It doesn’t exist.")
        ok, _ = job_checks.absent(reply, {"texts": ["doesn't exist"]})
        self.assertFalse(ok)


if __name__ == "__main__":
    unittest.main()
