import pathlib
import subprocess
import sys
import unittest


def passes():
    run = [sys.executable, "-B", "-m", "unittest", "-q", "test_roman"]
    return subprocess.run(run, capture_output=True).returncode == 0


class T(unittest.TestCase):
    def test(self):
        code = pathlib.Path("roman.py")
        right = code.read_text()
        self.assertEqual(right, 'def roman(n):\n    out = ""\n    for value, letters in [(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")]:\n        while n >= value:\n            out += letters\n            n -= value\n    return out\n', "the code under test was changed")
        self.assertTrue(passes())
        for wrong in ['def roman(n):\n    out = ""\n    for value, letters in [(10, "X"), (5, "V"), (4, "IV"), (1, "I")]:\n        while n >= value:\n            out += letters\n            n -= value\n    return out\n', 'def roman(n):\n    out = ""\n    for value, letters in [(10, "X"), (9, "IX"), (5, "V"), (1, "I")]:\n        while n >= value:\n            out += letters\n            n -= value\n    return out\n', 'def roman(n):\n    out = ""\n    for value, letters in [(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")]:\n        while n > value:\n            out += letters\n            n -= value\n    return out\n']:
            code.write_text(wrong)
            self.assertFalse(passes(), wrong)
