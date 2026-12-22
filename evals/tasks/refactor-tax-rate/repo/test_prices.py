import unittest

from prices import book


class T(unittest.TestCase):
    def test(self):
        self.assertEqual(book(10), 11.9)
