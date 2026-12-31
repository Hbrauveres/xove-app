"""python3 -m unittest discover tools"""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import unchanged


class Unchanged(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(folder.name)
        for name in ("same.rs", "other.rs"):
            Path(name).write_text(name)
        Path(".gitignore").write_text("/target")
        self.git("init", "-q")
        self.git("add", ".")

    def git(self, *what):
        subprocess.run(["git", *what], check=True)

    def is_old(self, name):
        return Path(name).stat().st_mtime == unchanged.OLD

    def test_with_nothing_built_every_date_is_old(self):
        self.assertEqual(unchanged.date(), (3, 0))
        self.assertTrue(self.is_old("same.rs"))

    def test_only_what_is_as_it_was_gets_an_old_date(self):
        unchanged.keep()
        Path("other.rs").write_text("changed")
        Path("new.rs").write_text("new")
        self.git("add", ".")
        self.assertEqual(unchanged.date(), (2, 2))
        self.assertTrue(self.is_old("same.rs"))
        self.assertFalse(self.is_old("other.rs"))
        self.assertFalse(self.is_old("new.rs"))

    def test_one_that_is_gone_is_no_trouble(self):
        unchanged.keep()
        Path("other.rs").unlink()
        self.assertEqual(unchanged.date(), (2, 0))

    def test_what_was_built_from_nobody_knows_what_is_built_again(self):
        Path("target").mkdir()
        self.assertEqual(unchanged.date(), (0, 3))


if __name__ == "__main__":
    unittest.main()
