import pathlib
import subprocess
import sys
import unittest


def passes():
    run = [sys.executable, "-B", "-m", "unittest", "-q", "test_duration"]
    return subprocess.run(run, capture_output=True).returncode == 0


class T(unittest.TestCase):
    def test(self):
        code = pathlib.Path("duration.py")
        right = code.read_text()
        self.assertEqual(right, 'def seconds(text):\n    units = {"s": 1, "m": 60, "h": 3600}\n    if len(text) < 2 or text[-1] not in units or not text[:-1].isdigit():\n        raise ValueError(text)\n    return int(text[:-1]) * units[text[-1]]\n', "the code under test was changed")
        self.assertTrue(passes())
        for wrong in ['def seconds(text):\n    units = {"s": 1, "m": 100, "h": 3600}\n    if len(text) < 2 or text[-1] not in units or not text[:-1].isdigit():\n        raise ValueError(text)\n    return int(text[:-1]) * units[text[-1]]\n', 'def seconds(text):\n    units = {"s": 1, "m": 60, "h": 360}\n    if len(text) < 2 or text[-1] not in units or not text[:-1].isdigit():\n        raise ValueError(text)\n    return int(text[:-1]) * units[text[-1]]\n', 'def seconds(text):\n    units = {"s": 1, "m": 60, "h": 3600}\n    if len(text) < 2 or text[-1] not in units or not text[:-1].isdigit():\n        return 0\n    return int(text[:-1]) * units[text[-1]]\n']:
            code.write_text(wrong)
            self.assertFalse(passes(), wrong)
