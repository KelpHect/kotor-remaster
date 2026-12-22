"""Regression checks for the engine's headless verification scripts."""

import sys
import unittest
from pathlib import Path
from subprocess import CompletedProcess
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "engine" / "scripts"))
try:
    import audit_dialogue_lookups as dialogue
    import check_vm_corpus
    import sweep_modules
finally:
    sys.path.pop(0)


class EngineGateTests(unittest.TestCase):
    def test_inactive_reply_display_needs_separate_review(self):
        gff = Mock()
        gff.fields_of.side_effect = lambda i: {0: [Mock(label="EntryList")],
                                                1: [Mock(label="RepliesList")]}.get(i, [])
        gff.list_of.side_effect = lambda field: (1, [1 if field.label == "EntryList" else 2])
        link = {"Index": 3, "Active": "Unknown", "DisplayInactive": 1}
        gff.as_dict.side_effect = lambda i: link if i == 2 else {}
        with self.assertRaisesRegex(ValueError, "DisplayInactive"):
            list(dialogue.sites(gff, {"unknown"}))
        link["DisplayInactive"] = 0
        self.assertIn(("E0", "RepliesList[0].Active", "R3", "unknown"),
                      list(dialogue.sites(gff, {"unknown"})))

    def test_dialogue_paths_preserve_duplicate_calls_and_literal_zero(self):
        records = [
            ("start", "first", "E0", "0"),
            ("start", "second", "E1", ""),
            ("E0", "link", "R0", "missing"),
            ("E1", "link", "R0", "missing"),
            ("E1", "other", "R0", "available"),
            ("R0", "loop", "E1", ""),
            ("R0", "Script", "", "action"),
            ("E2", "Script", "", "action"),
        ]
        rows, blocked, terminal = dialogue.classify(records, {"0", "missing", "action"})
        self.assertEqual(blocked, {"E0"})
        self.assertFalse(terminal)
        self.assertEqual([row[-3:] for row in rows], [
            ("possible", "blocked", "false"),
            ("behind_missing_condition", "alternate_path", "false"),
            ("possible", "alternate_path", "false"),
            ("possible", "", "no_action"),
            ("unlinked", "", "no_action"),
        ])

    def test_missing_only_outgoing_link(self):
        records = [("start", "first", "E0", ""), ("E0", "choice", "R0", ""),
                   ("R0", "only", "E1", "missing"), ("E1", "next", "R1", "")]
        _, blocked, terminal = dialogue.classify(records, {"missing"})
        self.assertEqual(blocked, {"E1", "R1"})
        self.assertEqual(terminal, {"R0"})

    def test_dialogue_log_rejects_inventory_and_behavior_drift(self):
        with TemporaryDirectory() as folder:
            inventory = Path(folder) / "refs.tsv"
            inventory.write_text("module\tdialogue\tscript\tarchive\nm\td\t0\t-\n", encoding="utf-8")
            log = Path(folder) / "run.log"
            lookup = "dialogue lookup: module=m dlg=d missing=0 archive=-\n"
            summary = "dialogue fallback: conditions=1 actions=0 passed=1\n"
            log.write_text(lookup + summary, encoding="utf-8")
            self.assertEqual(dialogue.inventory(inventory, log), {("m", "d", "0"): "-"})
            dialogue.check_behavior(log, [("false",)])
            for drift in ("", lookup * 2, lookup.replace("archive=-", "archive=sibling")):
                log.write_text(drift + summary, encoding="utf-8")
                with self.assertRaises(ValueError):
                    dialogue.inventory(inventory, log)
            for drift in ("", summary * 2, summary.replace("passed=1", "passed=0")):
                log.write_text(lookup + drift, encoding="utf-8")
                with self.assertRaises(ValueError):
                    dialogue.check_behavior(log, [("false",)])

    def test_script_identity_in_both_modes(self):
        oracle = {"files": [{"file": "a"}, {"file": "b"}]}
        for compare in (check_vm_corpus.compare_default, check_vm_corpus.compare_functional):
            with self.subTest(compare=compare.__name__):
                self.assertEqual(compare(oracle["files"], oracle)[0], [])
                failures, counts = compare([{"file": "a"}, {"file": "a"}, {"file": "c"}], oracle)
                self.assertEqual(counts["missing"], 1)
                self.assertCountEqual([row["got"] for row in failures], ["duplicate", "extra", None])

    def test_scene_requires_matching_identity_and_counts(self):
        counts = ("rooms: 1 vertices: 2 textures: 3 entities: 4 entity meshes: 5 "
                  "triggers: 0 warnings: 0 script hooks: 0 encounter volumes: 0")
        for name, stats, ok in [("DANM13", counts, True), ("other", counts, False), ("danm13", "warnings: 0", False)]:
            output = f"KotOR module {name} area test\n{stats}"
            with patch.object(sweep_modules.subprocess, "run", return_value=CompletedProcess([], 0, output, "")):
                row = sweep_modules.run_one(Path("engine"), Path("install"), "danm13")
                self.assertEqual(row["error"] is None, ok)
