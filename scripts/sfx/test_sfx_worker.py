"""Tests for sfx_worker.py. They need numpy and soundfile, not a GPU or the model.

    sfx-venv/Scripts/python.exe -I scripts/sfx/test_sfx_worker.py
"""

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

        def render(request):
            cls.seen.append(request)
            if request["prompt"] == "explode":
                raise RuntimeError("out of memory")
            frames = int(request["duration_seconds"] * 8000)
            return numpy.zeros((frames, 2), dtype=numpy.float32)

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
                return reply.status, reply.headers["Content-Type"], reply.read()
        except urllib.error.HTTPError as error:
            return error.code, error.headers["Content-Type"], error.read()

    def test_health_says_ok(self):
        with urllib.request.urlopen(f"http://127.0.0.1:{self.port}/health", timeout=10) as reply:
            self.assertEqual(json.load(reply), {"status": "ok"})

    def test_a_good_request_gets_a_wav_of_the_length_asked_for(self):
        status, kind, data = self.post(body(prompt="a door", duration_seconds=2))

        self.assertEqual((status, kind), (200, "audio/wav"))
        import soundfile

        samples, rate = soundfile.read(io.BytesIO(data))
        self.assertEqual((len(samples), rate), (16000, 8000))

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


if __name__ == "__main__":
    unittest.main()
