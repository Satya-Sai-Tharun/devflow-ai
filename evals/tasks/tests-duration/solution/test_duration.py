import unittest

from duration import seconds


class T(unittest.TestCase):
    def test(self):
        self.assertEqual([seconds(t) for t in ("5s", "2m", "1h")], [5, 120, 3600])
        for bad in ("", "s", "5d", "-1s"):
            with self.assertRaises(ValueError):
                seconds(bad)
