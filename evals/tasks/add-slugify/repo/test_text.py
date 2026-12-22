import unittest

from text import shout


class T(unittest.TestCase):
    def test(self):
        self.assertEqual(shout("a"), "A")
