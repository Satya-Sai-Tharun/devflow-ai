import unittest

from notes import Note


class T(unittest.TestCase):
    def test(self):
        a, b = Note("a"), Note("b")
        a.tag("x")
        self.assertEqual((a.tags, b.tags), (["x"], []))
