import unittest

from calc import double


class T(unittest.TestCase):
    def test(self):
        self.assertEqual(double(2), 4)
        self.assertEqual(double(2), 5)
