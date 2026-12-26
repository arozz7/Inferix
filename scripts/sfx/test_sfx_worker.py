"""Tests for sfx_worker.py. They need numpy and soundfile, not a GPU or the model.

    sfx-venv/Scripts/python.exe -I scripts/sfx/test_sfx_worker.py
"""

import contextlib
import io
import json
import threading
import unittest
import urllib.error
import urllib.request
from http.server import ThreadingHTTPServer
from pathlib import Path
import sys

import numpy

sys.path.insert(0, str(Path(__file__).resolve().parent))
import sfx_moss  # noqa: E402
import sfx_worker  # noqa: E402


def body(**fields) -> bytes:
    return json.dumps(fields).encode()


class ParseRequestTests(unittest.TestCase):
    def test_a_bare_prompt_gets_the_defaults(self):
        request = sfx_worker.parse_request(body(prompt="a door"))

        self.assertEqual(
            request,
            {"prompt": "a door", "negative_prompt": "", "duration_seconds": 5.0, "steps": 100, "seed": 0},
        )

    def test_what_is_sent_is_kept(self):
        request = sfx_worker.parse_request(
            body(prompt="rain", negative_prompt="music", duration_seconds=12, steps=40, seed=9)
        )

        self.assertEqual(request["duration_seconds"], 12.0)
        self.assertEqual((request["negative_prompt"], request["steps"], request["seed"]), ("music", 40, 9))

    def test_bad_requests_are_refused(self):
        bad = [
            b"not json",
            b"[1]",
            body(),
            body(prompt="  "),
            body(prompt=3),
            body(prompt="a" * 501),
            body(prompt="a", duration_seconds=0.1),
            body(prompt="a", duration_seconds=48),
            body(prompt="a", duration_seconds="5"),
            body(prompt="a", duration_seconds=True),
            body(prompt="a", steps=0),
            body(prompt="a", steps=1.5),
            body(prompt="a", seed=-1),
        ]
        for case in bad:
            with self.assertRaises(sfx_worker.BadRequest, msg=case):
                sfx_worker.parse_request(case)


class EncodeWavTests(unittest.TestCase):
    def test_samples_become_a_wav_file_of_the_same_length(self):
        samples = numpy.zeros((4410, 2), dtype=numpy.float32)

        wav = sfx_worker.encode_wav(samples, 44100)

        self.assertEqual(wav[:4], b"RIFF")
        self.assertEqual(wav[8:12], b"WAVE")
        import soundfile

        data, rate = soundfile.read(io.BytesIO(wav))
        self.assertEqual((data.shape, rate), ((4410, 2), 44100))

    def test_samples_outside_the_range_are_clipped_not_wrapped(self):
        wav = sfx_worker.encode_wav(numpy.array([[3.0], [-3.0]], dtype=numpy.float32), 8000)

        import soundfile

        data, _ = soundfile.read(io.BytesIO(wav))
        self.assertTrue(data[0] > 0.99 and data[1] < -0.99)


class ServerTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.seen = []

        def render(request, attempt):
            cls.seen.append(request)
            if request["prompt"] == "explode":
                raise RuntimeError("out of memory")
            frames = int(request["duration_seconds"] * 8000)
            return numpy.full((frames, 2), 0.1, dtype=numpy.float32)

        maker = sfx_worker.SoundMaker(render, 8000)
        cls.server = ThreadingHTTPServer(("127.0.0.1", 0), sfx_worker.make_handler(maker))
        cls.port = cls.server.server_address[1]
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()

    def post(self, payload: bytes):
        request = urllib.request.Request(f"http://127.0.0.1:{self.port}/generate", payload)
        try:
            with urllib.request.urlopen(request, timeout=10) as reply:
                self.last_headers = reply.headers
                return reply.status, reply.headers["Content-Type"], reply.read()
        except urllib.error.HTTPError as error:
            return error.code, error.headers["Content-Type"], error.read()

    def test_health_says_ok(self):
        with urllib.request.urlopen(f"http://127.0.0.1:{self.port}/health", timeout=10) as reply:
            self.assertEqual(json.load(reply), {"status": "ok"})

    def test_a_good_request_gets_a_wav_of_the_length_asked_for(self):
        status, kind, data = self.post(body(prompt="a door", duration_seconds=2, seed=5))

        self.assertEqual((status, kind), (200, "audio/wav"))
        import soundfile

        samples, rate = soundfile.read(io.BytesIO(data))
        self.assertEqual((len(samples), rate), (16000, 8000))

    def test_the_seed_used_is_reported_in_a_header(self):
        self.post(body(prompt="a door", seed=5))

        self.assertEqual(self.last_headers["X-Seed"], "5")

    def test_a_bad_request_gets_400_with_the_reason(self):
        status, kind, data = self.post(body(prompt=""))

        self.assertEqual((status, kind), (400, "application/json"))
        self.assertIn("prompt", json.loads(data)["error"]["message"])

    def test_a_failure_in_the_model_gets_500_with_what_went_wrong(self):
        status, _, data = self.post(body(prompt="explode"))

        self.assertEqual(status, 500)
        self.assertIn("out of memory", json.loads(data)["error"]["message"])

    def test_other_paths_are_not_found(self):
        request = urllib.request.Request(f"http://127.0.0.1:{self.port}/other", b"{}")
        with self.assertRaises(urllib.error.HTTPError) as caught:
            urllib.request.urlopen(request, timeout=10)
        self.assertEqual(caught.exception.code, 404)


def tone(frames=100, level=0.1):
    return numpy.full((frames, 1), level, dtype=numpy.float32)


class SilenceGuardTests(unittest.TestCase):
    """Some MOSS clips come out as pure silence; the maker tries again."""

    def maker(self, silent_attempts, max_seconds=47.0):
        self.calls = []

        def render(request, attempt):
            self.calls.append((request["seed"], attempt))
            return tone(level=0.0 if attempt in silent_attempts else 0.1)

        return sfx_worker.SoundMaker(render, 8000, max_seconds)

    def test_an_audible_clip_is_returned_at_once_with_its_seed(self):
        maker = self.maker(silent_attempts=())

        _, seed = maker.make(body(prompt="a", seed=10))

        self.assertEqual((seed, self.calls), (10, [(10, 0)]))

    def test_a_silent_clip_is_made_again_with_the_next_seed_and_the_attempt_number(self):
        maker = self.maker(silent_attempts=(0,))

        _, seed = maker.make(body(prompt="a", seed=10))

        self.assertEqual((seed, self.calls), (11, [(10, 0), (11, 1)]))

    def test_a_clip_at_the_noise_floor_counts_as_silent_but_a_quiet_one_does_not(self):
        # The "silent" MOSS clips were not zero: their peak was 5 or 6 steps of 16-bit audio.
        levels = {"noise": 1.6e-4, "quiet": 5e-3}
        for name, level in levels.items():
            calls = []

            def render(request, attempt, level=level, calls=calls):
                calls.append(attempt)
                return tone(level=level if attempt == 0 else 0.1)

            sfx_worker.SoundMaker(render, 8000).make(body(prompt="a", seed=1))

            self.assertEqual(len(calls), 2 if name == "noise" else 1, name)

    def test_three_silent_clips_are_an_error_that_says_so(self):
        maker = self.maker(silent_attempts=(0, 1, 2))

        with self.assertRaises(sfx_worker.SilentClip) as caught:
            maker.make(body(prompt="a", seed=10))

        self.assertIn("silent", str(caught.exception))
        self.assertEqual(len(self.calls), 3)

    def test_a_clip_longer_than_the_model_allows_is_refused(self):
        maker = self.maker(silent_attempts=(), max_seconds=30.0)

        with self.assertRaises(sfx_worker.BadRequest):
            maker.make(body(prompt="a", duration_seconds=31))
        maker.make(body(prompt="a", duration_seconds=30))


class LoadStageTests(unittest.TestCase):
    def test_a_stage_is_a_marked_line_that_inferix_logs(self):
        out = io.StringIO()

        with contextlib.redirect_stdout(out):
            sfx_worker.stage("importing torch")

        self.assertEqual(out.getvalue(), "[load] importing torch\n")


class MossLatentTests(unittest.TestCase):
    def test_the_latent_is_the_clip_plus_the_margin_capped_at_thirty(self):
        self.assertEqual(sfx_moss.latent_seconds(4.0, 4.0, 0), 8)
        self.assertEqual(sfx_moss.latent_seconds(4.2, 4.0, 0), 9)

    def test_each_new_attempt_adds_two_seconds(self):
        self.assertEqual(sfx_moss.latent_seconds(4.0, 4.0, 1), 10)
        self.assertEqual(sfx_moss.latent_seconds(4.0, 4.0, 2), 12)

    def test_the_latent_never_exceeds_the_models_thirty_seconds(self):
        self.assertEqual(sfx_moss.latent_seconds(29.0, 4.0, 2), 30)
        self.assertEqual(sfx_moss.latent_seconds(30.0, 4.0, 0), 30)


if __name__ == "__main__":
    unittest.main()
