import unittest

from notes import Note


class T(unittest.TestCase):
    def test(self):
        note = Note("a", ["x"])
        note.tag("y")
        self.assertEqual(note.tags, ["x", "y"])
