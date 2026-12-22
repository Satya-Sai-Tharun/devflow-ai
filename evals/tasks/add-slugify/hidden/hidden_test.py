import unittest

from text import slugify


class T(unittest.TestCase):
    def test(self):
        self.assertEqual(slugify("Hello, World!"), "hello-world")
        self.assertEqual(slugify("  --A  b__c 9 "), "a-b-c-9")
        self.assertEqual(slugify("!!!"), "")
