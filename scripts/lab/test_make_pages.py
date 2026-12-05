"""Check that the page generator writes the same files every time."""

import hashlib
import tempfile
import unittest
from pathlib import Path

import make_pages


def digests(folder: Path) -> dict[str, str]:
    """Return a sha256 for each file in the folder."""
    return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(folder.iterdir())}


class MakePagesTest(unittest.TestCase):
    def test_same_files_every_run(self) -> None:
        with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
            make_pages.main(Path(a))
            make_pages.main(Path(b))
            self.assertEqual(digests(Path(a)), digests(Path(b)))

    def test_five_pages_with_expected_text(self) -> None:
        with tempfile.TemporaryDirectory() as a:
            make_pages.main(Path(a))
            names = sorted(p.name for p in Path(a).iterdir())
            self.assertEqual(len([n for n in names if n.endswith(".png")]), 5)
            self.assertEqual(len([n for n in names if n.endswith(".expected.txt")]), 5)


if __name__ == "__main__":
    unittest.main()
