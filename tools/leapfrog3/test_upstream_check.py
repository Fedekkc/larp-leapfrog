"""Tests of upstream_check.py on a small repository made here: no network, no upstream."""
import os
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import upstream_check as uc

WHO = {"GIT_AUTHOR_NAME": "t", "GIT_AUTHOR_EMAIL": "t@t", "GIT_COMMITTER_NAME": "t", "GIT_COMMITTER_EMAIL": "t@t", "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull}
MOD = "native/crates/clancy-native-pc/src/render/"


class Pure(unittest.TestCase):
    def test_versions_are_ordered_as_numbers_and_dates_are_none(self):
        tags = ["v3.1.3", "v3.1.4", "v3.1.10", "v3.2.0", "v2026.12.06", "v3.1.4-test.1", "v3.0.0", "v3.1.4"]
        self.assertEqual(uc.newer(tags, "v3.1.3"), ["v3.1.4", "v3.1.10", "v3.2.0"])
        self.assertEqual(uc.newer(tags, "v3.2.0"), [])

    def test_hunks_of_a_diff_without_context(self):
        text = "--- a/x.rs\n+++ b/x.rs\n@@ -10,2 +10,3 @@ fn a\n@@ -20,0 +22,4 @@\n@@ -30 +35,0 @@\n"
        self.assertEqual(uc.hunks(text), {"x.rs": [(10, 11, 10, 12), (20, 21, 22, 25), (30, 30, 35, 36)]})

    def test_near_lines_clash_and_far_ones_do_not(self):
        self.assertEqual(uc.clashes([(10, 12)], [(15, 15)], near=3), [((10, 12), (15, 15))])
        self.assertEqual(uc.clashes([(10, 12)], [(16, 20)], near=3), [])
        self.assertEqual(uc.clashes([(10, 12)], [(1, 6)], near=3), [])

    def test_the_base_is_what_version_names(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "VERSION")
            with open(path, "w") as f:
                f.write("3.1.4-leapfrog3.1\n")
            self.assertEqual(uc.based(path), "v3.1.4")
            self.assertIsNone(uc.based(os.path.join(d, "none")))


class OnARepository(unittest.TestCase):
    """base -> fork (a hook in files_card.rs and hooks.rs, a module of its own) and base -> v9.9.9 (upstream moves on)."""

    @classmethod
    def setUpClass(cls):
        cls.dir = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        cls.old = (os.getcwd(), dict(os.environ))
        os.chdir(cls.dir.name)
        os.environ.update(WHO)
        lines = lambda n, **at: "".join(at.get(f"l{i}", f"// line {i}\n") for i in range(1, n + 1))
        cls.write(MOD + "files_card.rs", lines(60, l5="const ROOM: u64 = 384 << 20;\n", l40="fn fetch_back() {}\n"))
        cls.write(MOD + "hooks.rs", lines(60, l30="    && used + super::strayed::RECLAIM_ROOM <= room\n"))
        cls.write(MOD + "strayed.rs", "pub(super) const RECLAIM_ROOM: u64 = 384 << 20;\npub(super) fn bytes() -> u64 { 0 }\n")
        cls.write(MOD + "other.rs", lines(10))
        cls.write("VERSION", "9.9.8\n")
        cls.commit("base", "v9.9.8")
        cls.git("checkout", "-q", "-b", "fork")
        cls.write(MOD + "files_card.rs", lines(60, l5="const ROOM: u64 = 384 << 20;\n", l20="// ours\n", l40="fn fetch_back() {}\n"))
        cls.write(MOD + "hooks.rs", lines(60, l30="    && super::fork_room::fits(used, super::strayed::bytes(), room)\n"))
        cls.write(MOD + "fork_room.rs", "pub(super) fn fits() {}\n")
        cls.write("VERSION", "9.9.8-leapfrog3.1\n")
        cls.commit("the fork")
        cls.git("checkout", "-q", "-b", "up", "v9.9.8")
        # Upstream: far from our line in files_card.rs, on our line in hooks.rs, a number and a function of strayed.rs, and a file we have no hook in.
        cls.write(MOD + "files_card.rs", lines(60, l5="const ROOM: u64 = 256 << 20;\n", l40="fn fetch_back() {}\n", l55="// theirs\n"))
        cls.write(MOD + "hooks.rs", lines(60, l30="    && used + super::strayed::RECLAIM_ROOM + 1 <= room\n"))
        cls.write(MOD + "strayed.rs", "pub(super) const RECLAIM_ROOM: u64 = 256 << 20;\npub(super) fn bytes(of: u32) -> u64 { 0 }\n")
        cls.commit("Native engine: pace heap freeing on 8 GB cards")
        cls.write(MOD + "other.rs", lines(11))
        cls.commit("Launcher: a new button")
        cls.write("VERSION", "9.9.9\n")
        cls.commit("Version 9.9.9", "v9.9.9")
        with open("watch.tsv", "w") as f:
            f.write(f"# a comment\n{MOD}files_card.rs\tROOM\tfetch_back's room\n{MOD}files_card.rs\tfetch_back\tstays\n")
        cls.watch = uc.watched
        uc.watched = lambda: cls.watch("watch.tsv")

    @classmethod
    def tearDownClass(cls):
        uc.watched = cls.watch
        os.chdir(cls.old[0])
        os.environ.clear()
        os.environ.update(cls.old[1])
        cls.dir.cleanup()

    @staticmethod
    def git(*args):
        subprocess.run(["git", *args], check=True, stdout=subprocess.PIPE, stderr=subprocess.PIPE)

    @staticmethod
    def write(path, text):
        if os.path.dirname(path):
            os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", newline="\n") as f:
            f.write(text)

    @classmethod
    def commit(cls, title, tag=None):
        if not os.path.isdir(".git"):
            cls.git("init", "-q", "-b", "main")
        cls.git("add", "-A")
        cls.git("commit", "-q", "-m", title)
        if tag:
            cls.git("tag", tag)

    def test_the_hooks_are_found_not_listed(self):
        changed, added = uc.hooks("v9.9.8", "fork")
        self.assertEqual(sorted(changed), ["VERSION", MOD + "files_card.rs", MOD + "hooks.rs"])
        self.assertEqual(added, [MOD + "fork_room.rs"])
        self.assertEqual(uc.uses("v9.9.8", "fork", added), [(MOD + "strayed.rs", "bytes")])

    def test_the_report_says_where_it_clashes_and_what_moved(self):
        lines, likely, moved = uc.report("v9.9.8", "fork", "v9.9.9")
        text = "\n".join(lines)
        row = lambda name: next(l for l in lines if l.startswith(f"| `{name}`"))
        self.assertIn("LIKELY CONFLICT", row(MOD + "hooks.rs"))
        self.assertIn("should merge by itself", row(MOD + "files_card.rs"))
        self.assertIn("LIKELY CONFLICT", row("VERSION"))
        self.assertNotIn("other.rs", text.split("## 2.")[0])
        # The trial merge agrees, and adds nothing.
        self.assertEqual(sorted(uc.trial("fork", "v9.9.9")), ["VERSION", MOD + "hooks.rs"])
        self.assertEqual(likely, 2)
        # A number of the list, and a function our lines call, changed; `fetch_back` did not and is not shown.
        self.assertIn("| `files_card.rs` | `ROOM` | `const ROOM: u64 = 384 << 20;` | `const ROOM: u64 = 256 << 20;` | fetch_back's room |", lines)
        self.assertTrue(any(l.startswith("| `strayed.rs` | `bytes` |") and "of: u32" in l and "called by the fork" in l for l in lines))
        self.assertNotIn("`fetch_back`", text)
        self.assertEqual(moved, 2)
        self.assertIn("pace heap freeing on 8 GB cards", text)
        self.assertIn("(1 other commits: Launcher: a new button)", text)

    def test_nothing_new_is_nothing_to_do(self):
        lines, likely, moved = uc.report("v9.9.8", "fork", "v9.9.8")
        self.assertEqual((likely, moved), (0, 0))
        self.assertIn("nothing to do", lines[-1])

    def test_the_backtest_looks_at_the_last_version(self):
        self.git("checkout", "-q", "-b", "fork2", "v9.9.9")
        with open(MOD + "hooks.rs", newline="") as f:
            text = f.read()
        self.write(MOD + "hooks.rs", text.replace("// line 31\n", "// ours\n"))
        self.commit("the fork again")
        lines, likely, _ = uc.report("v9.9.9", "fork2", None, back="v9.9.8")
        self.assertEqual(likely, 1)
        self.assertIn("BACKTEST: of 1 files with hooks, 1 were changed by v9.9.8..v9.9.9 and 1 on the very lines", lines[-1])

    def test_main_ends_with_one_when_there_is_something_to_resolve(self):
        with open(os.devnull, "w") as null:
            out, sys.stdout = sys.stdout, null
            try:
                self.assertEqual(uc.main(["v9.9.9", "--base", "v9.9.8", "--fork", "fork"]), 1)
                self.assertEqual(uc.main(["v9.9.8", "--base", "v9.9.8", "--fork", "fork"]), 0)
            finally:
                sys.stdout = out


if __name__ == "__main__":
    unittest.main()
