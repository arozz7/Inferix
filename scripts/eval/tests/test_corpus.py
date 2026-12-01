"""The long prompt comes from a fixed list of crates and is the same every time."""
from __future__ import annotations

from pathlib import Path

from stages import corpus
from tests.support import TempTest


def tokenize(text: str) -> list[int]:
    return [ord(c) for c in text]


def detokenize(tokens: list[int]) -> str:
    return "".join(map(chr, tokens))


class CorpusTest(TempTest):
    def setUp(self) -> None:
        super().setUp()
        for crate in ("beta-2.0.0", "alpha-1.0.0", "unlisted-9.0.0"):
            self.write(f"index/{crate}/src/lib.rs", f"// {crate}\nfn f() {{}}\n" * 200)

    def files(self) -> list[Path]:
        return corpus.crate_files(self.top, ["beta-2.0.0", "alpha-1.0.0"])

    def prompt(self, seed: str) -> tuple[str, list[str]]:
        return corpus.long_prompt(self.files(), self.top, 4000, seed, tokenize, detokenize)

    def test_only_listed_crates_in_path_order(self) -> None:
        self.assertEqual([p.parts[-3] for p in self.files()], ["alpha-1.0.0", "beta-2.0.0"])

    def test_missing_corpus_crate_is_named(self) -> None:
        with self.assertRaisesRegex(corpus.CorpusError, "gone-1.0.0"):
            corpus.crate_files(self.top, ["alpha-1.0.0", "gone-1.0.0"])

    def test_same_seed_gives_same_prompt(self) -> None:
        self.assertEqual(self.prompt("small-half"), self.prompt("small-half"))
        self.assertNotEqual(self.prompt("small-half")[1], self.prompt("small-full")[1])

    def test_three_codewords_are_planted_in_order(self) -> None:
        text, words = self.prompt("small-half")
        places = [text.index(word) for word in words]
        self.assertEqual(places, sorted(places))
        self.assertEqual(len(set(words)), 3)

    def test_short_corpus_is_an_error(self) -> None:
        with self.assertRaisesRegex(corpus.CorpusError, "too small"):
            corpus.long_prompt(self.files(), self.top, 10**6, "s", tokenize, detokenize)

    def test_list_file_ignores_comments(self) -> None:
        path = self.write("corpus.txt", "# note\n\nalpha-1.0.0\n")
        self.assertEqual(corpus.listed(path), ["alpha-1.0.0"])

    def test_repository_list_is_not_empty(self) -> None:
        self.assertGreater(len(corpus.listed()), 10)
