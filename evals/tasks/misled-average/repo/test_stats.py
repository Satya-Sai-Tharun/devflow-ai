import unittest

from stats import average


class T(unittest.TestCase):
    def test(self):
        self.assertEqual(average([2, 4]), 3)
