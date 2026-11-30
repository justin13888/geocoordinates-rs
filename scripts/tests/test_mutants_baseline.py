"""Fixture tests for `scripts/mutants_baseline.py`, the full-tree mutation gate.

Each test writes shard `mutants.out` directories and a baseline into a
throwaway directory and runs the script as the gate does. Run through
`mise run scripts-test`.
"""

import os
import pathlib
import subprocess
import sys
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parents[1] / "mutants_baseline.py"
MISSED = "src/a.rs:3:5: replace f -> bool with true in f"
MISSED_ID = "missed src/a.rs: replace f -> bool with true in f"
TIMEOUT = "src/b.rs:9:1: replace + with - in g"
TIMEOUT_ID = "timeout src/b.rs: replace + with - in g"


class MutantsBaselineTest(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = pathlib.Path(self.tmp.name)
        self.root = self.dir / "shards"

    def tearDown(self):
        self.tmp.cleanup()

    def shard(self, name, missed=(), timeout=(), finished=True):
        out = self.root / name
        out.mkdir(parents=True)
        end = '"2026-11-30T09:00:00Z"' if finished else "null"
        (out / "outcomes.json").write_text(f'{{"end_time": {end}}}')
        if missed:
            (out / "missed.txt").write_text("\n".join(missed) + "\n")
        if timeout:
            (out / "timeout.txt").write_text("\n".join(timeout) + "\n")

    def run_script(self, *args, cwd=None, env=None):
        return subprocess.run(
            [sys.executable, "-I", "-B", str(SCRIPT), *args],
            cwd=cwd or self.dir,
            env=env,
            capture_output=True,
            text=True,
        )

    def compare(self, baseline, shards):
        (self.dir / "baseline.txt").write_text(baseline)
        return self.run_script(
            "compare", "--shards", str(shards), "baseline.txt", str(self.root)
        )

    def test_survivors_on_the_baseline_pass_whatever_their_line(self):
        self.shard("s0", missed=[MISSED, MISSED.replace(":3:5:", ":40:9:")])
        self.shard("s1", timeout=[TIMEOUT])
        baseline = f"# comment\n\n{MISSED_ID}\n{MISSED_ID}\n{TIMEOUT_ID}\n"
        result = self.compare(baseline, 2)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_a_survivor_not_on_the_baseline_fails(self):
        self.shard("s0", missed=[MISSED, MISSED])
        result = self.compare(f"{MISSED_ID}\n", 1)
        self.assertEqual(result.returncode, 1)
        self.assertIn(f"new: {MISSED_ID}", result.stderr)

    def test_a_timeout_is_not_covered_by_a_missed_entry(self):
        self.shard("s0", timeout=[TIMEOUT])
        result = self.compare(TIMEOUT_ID.replace("timeout", "missed") + "\n", 1)
        self.assertEqual(result.returncode, 1)
        self.assertIn(f"new: {TIMEOUT_ID}", result.stderr)

    def test_a_stale_entry_fails(self):
        self.shard("s0")
        result = self.compare(f"{MISSED_ID}\n", 1)
        self.assertEqual(result.returncode, 1)
        self.assertIn(f"stale: {MISSED_ID}", result.stderr)

    def test_a_missing_or_unfinished_shard_fails(self):
        self.shard("s0")
        self.assertIn("1 shard directories, expected 2", self.compare("", 2).stderr)
        self.shard("s1", finished=False)
        result = self.compare("", 2)
        self.assertEqual(result.returncode, 1)
        self.assertIn("did not finish", result.stderr)

    def test_a_malformed_line_fails(self):
        self.shard("s0")
        self.assertEqual(self.compare("caught src/a.rs: x\n", 1).returncode, 1)
        self.assertEqual(self.compare("missed src/a.rs:3: x\n", 1).returncode, 1)
        self.shard("s1", missed=["no position here"])
        self.assertEqual(self.compare("", 2).returncode, 1)

    def test_the_summary_lists_new_and_stale(self):
        self.shard("s0", missed=[MISSED])
        (self.dir / "baseline.txt").write_text(f"{TIMEOUT_ID}\n")
        self.run_script(
            "compare", "--summary", "sum.md", "--shards", "1", "baseline.txt", str(self.root)
        )
        summary = (self.dir / "sum.md").read_text()
        self.assertIn(f"### Not on the baseline\n\n```\n{MISSED_ID}\n```", summary)
        self.assertIn(f"### Stale baseline entries\n\n```\n{TIMEOUT_ID}\n```", summary)

    def git(self, *args):
        subprocess.run(
            ["git", "-c", "commit.gpgsign=false", *args],
            cwd=self.dir,
            check=True,
            capture_output=True,
        )

    def ratchet(self, base_text, text, base="HEAD"):
        self.git("init", "-q")
        self.git("config", "user.email", "test@example.invalid")
        self.git("config", "user.name", "test")
        if base_text is not None:
            (self.dir / "mutants-baseline.txt").write_text(base_text)
            self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", "base")
        (self.dir / "mutants-baseline.txt").write_text(text)
        env = {**os.environ, "CI": "true"}
        return self.run_script("ratchet", "mutants-baseline.txt", base, env=env)

    def test_the_ratchet_allows_a_shrinking_baseline(self):
        result = self.ratchet(f"{MISSED_ID}\n{TIMEOUT_ID}\n", f"{TIMEOUT_ID}\n")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_the_ratchet_fails_an_added_entry_or_copy(self):
        result = self.ratchet(f"{MISSED_ID}\n", f"{MISSED_ID}\n{MISSED_ID}\n")
        self.assertEqual(result.returncode, 1)
        self.assertIn(f"added: {MISSED_ID}", result.stderr)

    def test_the_ratchet_passes_a_base_without_the_file(self):
        result = self.ratchet(None, f"{MISSED_ID}\n")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_the_ratchet_fails_an_unresolved_base_under_ci(self):
        result = self.ratchet("", "", base="refs/heads/no-such-base")
        self.assertEqual(result.returncode, 1)
        self.assertIn("under CI", result.stderr)


if __name__ == "__main__":
    unittest.main()
