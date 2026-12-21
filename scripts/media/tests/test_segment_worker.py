"""The segmentation worker's checks and masks. The model itself is tried only when
INFERIX_TEST_SAM3 names a SAM 3 folder (and `torch` and `transformers` can load it).

    python -m unittest discover -s scripts/media/tests
"""
import base64
import importlib.util
import io
import os
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parent.parent / "segment_worker.py"
WEIGHTS = os.environ.get("INFERIX_TEST_SAM3")


def libraries_present() -> bool:
    try:
        import numpy  # noqa: F401
        import PIL  # noqa: F401
    except ImportError:
        return False
    return True


def load_script():
    spec = importlib.util.spec_from_file_location("segment_worker", SCRIPT)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


@unittest.skipUnless(libraries_present(), "needs numpy and pillow")
class HelperTest(unittest.TestCase):
    def setUp(self) -> None:
        self.worker = load_script()

    def test_a_mask_round_trips_as_a_white_on_black_png(self) -> None:
        import numpy
        from PIL import Image

        mask = numpy.zeros((6, 8), dtype=bool)
        mask[2:4, 3:6] = True

        picture = Image.open(io.BytesIO(base64.b64decode(self.worker.encode_mask(mask))))

        self.assertEqual(picture.mode, "L")
        self.assertEqual(picture.size, (8, 6))
        self.assertEqual(numpy.asarray(picture).tolist(), (mask * 255).tolist())

    def test_a_picture_is_read_in_its_stored_orientation(self) -> None:
        from PIL import Image

        out = io.BytesIO()
        Image.new("RGB", (40, 20), "red").save(out, format="PNG")

        picture = self.worker.decode_image(base64.b64encode(out.getvalue()).decode())

        self.assertEqual(picture.size, (40, 20))
        self.assertEqual(picture.mode, "RGB")
        with self.assertRaises(ValueError):
            self.worker.decode_image("not a picture")

    def test_prompts_are_read_and_checked(self) -> None:
        read = self.worker.read_prompt

        self.assertEqual(read({"name": " helmet "}), ("name", "helmet"))
        self.assertEqual(read({"box": [1, 2, 30, 40]}), ("box", [1.0, 2.0, 30.0, 40.0]))
        self.assertEqual(
            read({"points": [[5, 6, 1], [7, 8, 0]]}), ("points", [(5.0, 6.0, 1), (7.0, 8.0, 0)])
        )
        for bad in (
            {}, {"name": ""}, {"name": 3}, {"box": [1, 2, 3]}, {"box": [30, 2, 10, 40]},
            {"points": []}, {"points": [[1, 2, 0]]}, {"points": [[1, 2, 5]]}, {"colour": "red"},
            {"name": "a", "box": [0, 0, 1, 1]}, "helmet", None,
        ):
            with self.assertRaises(ValueError, msg=repr(bad)):
                read(bad)

    def test_candidates_are_best_first(self) -> None:
        ordered = self.worker.best_first([(0.2, "a"), (0.9, "b"), (0.5, "c")])

        self.assertEqual([mask for _, mask in ordered], ["b", "c", "a"])


@unittest.skipUnless(WEIGHTS and Path(WEIGHTS).is_dir() and libraries_present(), "needs INFERIX_TEST_SAM3")
class ModelTest(unittest.TestCase):
    """A red disc on white: the box and the click both have to find it."""

    @classmethod
    def setUpClass(cls) -> None:
        import numpy
        from PIL import Image, ImageDraw

        cls.worker = load_script()
        cls.segmenter = cls.worker.Segmenter(WEIGHTS)
        picture = Image.new("RGB", (320, 240), "white")
        ImageDraw.Draw(picture).ellipse((100, 60, 220, 180), fill=(200, 20, 20))
        cls.picture = picture
        cls.disc = numpy.zeros((240, 320), dtype=bool)
        yy, xx = numpy.ogrid[:240, :320]
        cls.disc[((xx - 160) ** 2 + (yy - 120) ** 2) <= 60**2] = True

    def overlap(self, mask) -> float:
        return float((mask & self.disc).sum() / max(1, (mask | self.disc).sum()))

    def test_a_box_around_the_disc_selects_it(self) -> None:
        found = self.segmenter.by_box(self.picture, [95, 55, 225, 185])

        self.assertEqual(len(found), 3)
        self.assertGreater(self.overlap(found[0][1]), 0.9)
        self.assertEqual(found[0][1].shape, (240, 320))

    def test_a_click_on_the_disc_has_a_candidate_that_is_the_disc(self) -> None:
        found = self.segmenter.by_points(self.picture, [(160.0, 120.0, 1)])

        self.assertGreater(max(self.overlap(mask) for _, mask in found), 0.9)


if __name__ == "__main__":
    unittest.main()
