import unittest
import fetcher


class T(unittest.TestCase):
    def test_empty(self):
        self.assertEqual(fetcher.fetch_all([]), {})
