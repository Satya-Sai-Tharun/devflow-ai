import unittest

from roman import roman


class T(unittest.TestCase):
    def test(self):
        for n, want in [(1, "I"), (4, "IV"), (5, "V"), (9, "IX"), (10, "X"), (39, "XXXIX")]:
            self.assertEqual(roman(n), want)
