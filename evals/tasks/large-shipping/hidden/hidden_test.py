import unittest

from importlib import import_module


class T(unittest.TestCase):
    def test(self):
        for code in ['at', 'be', 'bg', 'ch', 'cy', 'cz', 'de', 'dk', 'ee', 'es', 'fi', 'fr', 'gr', 'hr', 'hu', 'ie', 'is', 'it', 'lt', 'lu', 'lv', 'mt', 'nl', 'no', 'pl', 'pt', 'ro', 'se', 'si', 'sk']:
            rules = import_module("shop.regions." + code)
            self.assertEqual(rules.shipping(rules.FREE_SHIPPING_FROM), 0, code)
            self.assertEqual(rules.shipping(rules.FREE_SHIPPING_FROM - 1), 7, code)
