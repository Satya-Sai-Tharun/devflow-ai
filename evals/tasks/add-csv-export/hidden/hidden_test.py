import unittest

import csv
import io

from people import export_csv


class T(unittest.TestCase):
    def test(self):
        people = [{"name": 'Lee, "Jo"', "age": 30}, {"name": "Ana", "age": 9}]
        rows = list(csv.reader(io.StringIO(export_csv(people), newline="")))
        self.assertEqual(rows, [["name", "age"], ['Lee, "Jo"', "30"], ["Ana", "9"]])
