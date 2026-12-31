"""python3 -m unittest discover tools"""
import contextlib
import io
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path

import programs


class Programs(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(folder.name)

    def said(self, package, code, test=True):
        """What Cargo says of a program that ends with `code`."""
        home = Path(package).resolve()
        home.mkdir(exist_ok=True)
        file = home / f"{package}-{code}"
        file.write_text(f"#!{sys.executable}\nimport os, sys\nopen('ran', 'a').write(' '.join(sys.argv[1:]))\nsys.exit({code})\n")
        file.chmod(0o755)
        return json.dumps({"reason": "compiler-artifact", "manifest_path": str(home / "Cargo.toml"),
                           "profile": {"test": test}, "executable": str(file)})

    def test_only_what_cargo_built_as_a_test_is_kept(self):
        messages = ["   Compiling app", self.said("app", 0), self.said("core", 0, test=False)]
        self.assertEqual([program["package"] for program in programs.built(messages)], ["app"])

    @unittest.skipIf(os.name == "nt", "the made-up programs are scripts")
    def test_each_runs_at_home_with_what_its_told_and_a_failure_is_counted(self):
        programs.pack(Path("kept"), [self.said("app", 0), self.said("app", 3), self.said("core", 5)])
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(programs.run(Path("kept"), ["app"], ["--skip", "e2e_"]), 1)
        self.assertEqual(Path("app/ran").read_text(), "--skip e2e_" * 2)
        self.assertFalse(Path("core/ran").exists())

    def test_nothing_to_run_is_a_failure(self):
        with self.assertRaises(SystemExit):
            programs.pack(Path("kept"), [])
        programs.pack(Path("kept"), [self.said("app", 0)])
        with self.assertRaises(SystemExit):
            programs.run(Path("kept"), ["share"], [])


if __name__ == "__main__":
    unittest.main()
