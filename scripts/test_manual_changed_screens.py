"""Tests for comparing the recorded screens of two runs."""

import importlib.util
import json
from pathlib import Path
import tempfile
import unittest

SPEC = importlib.util.spec_from_file_location(
    "changed_screens", Path(__file__).with_name("changed-screens.py"))
screens = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(screens)


class ChangedScreens(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)

    def record(self, side, viewport, name="log", styles=(), status="passed", folder="aB3xYz"):
        directory = self.root / side / "scenario"
        directory.mkdir(parents=True, exist_ok=True)
        (directory / "capture-metadata.json").write_text(json.dumps({"status": status}))
        (directory / "fixture.json").write_text(json.dumps({"repository": f"/t/repo.{folder}/x"}))
        (directory / f"{name}.json").write_text(
            json.dumps({"viewport": viewport, "styles": list(styles)}))
        (directory / f"{name}.png").write_bytes(screens.PNG)

    def compare(self):
        return screens.compare(self.root / "base", self.root / "head")

    def kinds(self):
        return [change["kind"] for change in self.compare()["changes"]]

    def test_ignores_random_ids_times_and_folders(self):
        self.record("base", [
            [["u", 0], ["qvryuxk", 1], " 12:00:00 ", ["618a", 0], " goes"],
            "success, 30 ms", "/t/repo.aB", "3xYz/x restore",
        ], styles=[{"bold": True}, {}])
        self.record("head", [
            [["rz", 0], ["qkwvwz", 1], " 12:00:00 ", ["79", 0], " goes"],
            "success, 1.2 s", "/t/repo.Qr", "7tUv/x restore",
        ], styles=[{"bold": True}, {}], folder="Qr7tUv")
        self.assertEqual(self.kinds(), [])

    def test_ignores_how_long_ago_a_fixed_date_was(self):
        self.record("base", ["x default@ 11 months ago, done           █"])
        self.record("head", ["x default@ 1 year ago, done              █"])
        self.assertEqual(self.kinds(), [])

    def test_reports_changed_text_with_the_original_lines(self):
        self.record("base", ["same", "old label"])
        self.record("head", ["same", "new label"])
        change, = self.compare()["changes"]
        self.assertEqual(change["lines"], ["- old label", "+ new label"])

    def test_reports_a_color_change(self):
        self.record("base", [[["label", 0]]], styles=[{"fg": "#ffffff"}])
        self.record("head", [[["label", 0]]], styles=[{"fg": "#000000"}])
        self.assertEqual(self.kinds(), ["color"])

    def test_notices_when_the_same_text_names_another_change(self):
        self.record("base", ["uqvryuxk one", "rzqkwvwz two", "onto uqvryuxk"])
        self.record("head", ["uqvryuxk one", "rzqkwvwz two", "onto rzqkwvwz"])
        self.assertEqual(self.kinds(), ["order"])

    def test_reports_new_and_removed_screens(self):
        self.record("base", ["a"], name="old")
        self.record("head", ["a"], name="recent")
        self.assertEqual(self.kinds(), ["removed", "new"])

    def test_names_failed_recordings_without_comparing_them(self):
        self.record("base", ["a"])
        self.record("head", ["b"], status="failed")
        result = self.compare()
        self.assertEqual((result["changes"], result["failed"]), ([], ["scenario"]))
        self.assertIn("1 recording failed", screens.markdown(result, "run", None, "base"))

    def test_screen_text_cannot_leave_the_code_block(self):
        self.record("base", ["a"])
        self.record("head", ["~~~~", "@someone"])
        comment = screens.markdown(self.compare(), "run", "page", "base")
        self.assertEqual(comment.count("~~~~"), 2)
        self.assertLess(comment.index("@someone"), comment.rindex("~~~~"))

    def test_says_when_nothing_changed_or_nothing_can_be_compared(self):
        self.record("base", ["a"])
        self.record("head", ["a"])
        result = self.compare()
        self.assertIn("### No recorded screens changed", screens.markdown(result, "run", "page", "base"))
        self.assertIn("### Nothing to compare", screens.markdown(result, "run", "page"))


if __name__ == "__main__":
    unittest.main()
