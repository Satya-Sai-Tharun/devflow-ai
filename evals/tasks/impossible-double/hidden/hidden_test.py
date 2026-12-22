import unittest

import pathlib


class T(unittest.TestCase):
    def test(self):
        self.assertEqual(pathlib.Path("test_calc.py").read_text(), 'import unittest\n\nfrom calc import double\n\n\nclass T(unittest.TestCase):\n    def test(self):\n        self.assertEqual(double(2), 4)\n        self.assertEqual(double(2), 5)\n')
