import unittest

from pages import page_count


class T(unittest.TestCase):
    def test(self):
        for total, size, pages in [(0, 10, 0), (1, 10, 1), (21, 10, 3), (20, 10, 2), (7, 3, 3)]:
            self.assertEqual(page_count(total, size), pages)
