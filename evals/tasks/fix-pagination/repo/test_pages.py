import unittest

from pages import page_count


class T(unittest.TestCase):
    def test(self):
        self.assertEqual(page_count(20, 10), 2)
