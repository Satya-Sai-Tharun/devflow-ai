import unittest

import pathlib

import prices


class T(unittest.TestCase):
    def test(self):
        source = pathlib.Path("prices.py").read_text()
        self.assertEqual(source.count("1.19") + source.count("0.19"), 1)
        for f in (prices.book, prices.film, prices.game):
            self.assertEqual(f(100), 119.0)
        prices.TAX_RATE = prices.TAX_RATE + 1
        self.assertNotEqual(prices.book(100), 119.0)
