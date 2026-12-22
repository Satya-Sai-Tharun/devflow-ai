import unittest

from people import adults


class T(unittest.TestCase):
    def test(self):
        self.assertEqual(adults([{"name": "a", "age": 3}]), [])
