import unittest

from shop.checkout import total


class T(unittest.TestCase):
    def test(self):
        self.assertEqual(total("de", [(1, 1)]), 8.23)
