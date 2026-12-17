"""Exercise the actual one-commit exporters against an isolated synthetic lab."""
from pathlib import Path
import shutil
import tempfile
import unittest

import export_carpetengine_repo as engine
import export_public_repo as public


class PublicExport(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.lab = self.root / "source"
        self.lab.mkdir()
        public.git(self.lab, "init", "-b", "main", "--template=")
        public.git(self.lab, "config", "user.name", "Fixture")
        public.git(self.lab, "config", "user.email", "test@example.invalid")
        (self.lab / public.PROVENANCE).mkdir(parents=True)
        for name in ("public-boundary-policy.json", "audit_public_tree.py"):
            shutil.copy2(Path(__file__).with_name(name), self.lab / public.PROVENANCE / name)
        (self.lab / public.MANIFEST).write_text('{"schema_version": 1, "assets": []}')
        for path in ("README.md", "play", "clients/browser/source.ts", "games/mc2/README.md",
                     "clients/browser/dist-hub/compiled.js", "clients/browser/.env.local",
                     "crates/sim-core/OBJECTIVE_CROSSWALK.md", "crates/sim-lobby/README.md",
                     "crates/demo/private/notes.md", "research/notes.md", "tribute/server.py",
                     ".github/workflows/site.yml", "new-lab/README.md"):
            file = self.lab / path
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text("committed\n")
        (self.lab / "play").chmod(0o755)
        (self.lab / "clients/browser/alias").symlink_to("source.ts")
        self.commit()

    def commit(self):
        public.git(self.lab, "add", "--force", "--all")
        public.git(self.lab, "commit", "-m", "private source history")

    def test_same_commit_despite_local_edits_and_staging(self):
        before = self.root / "before"
        expected = public.export(self.lab, before)
        (self.lab / "play").chmod(0o644)
        (self.lab / "clients/browser/source.ts").write_text("staged change")
        public.git(self.lab, "add", "clients/browser/source.ts")
        (self.lab / "clients/browser/source.ts").write_text("unstaged change")
        (self.lab / "README.md").unlink()
        after = self.root / "after"
        self.assertEqual(expected, public.export(self.lab, after))
        self.assertEqual(public.git(after, "rev-list", "--count", "HEAD").strip(), b"1")
        self.assertEqual(public.git(after, "remote"), b"")
        self.assertEqual((after / "play").stat().st_mode & 0o777, 0o755)
        self.assertTrue((after / "games/mc2/README.md").is_file())
        standalone = self.root / "engine"
        engine.export(self.lab, standalone)
        self.assertFalse((standalone / "games/mc2").exists())
        for guide in ("crates/sim-core/OBJECTIVE_CROSSWALK.md", "crates/sim-lobby/README.md"):
            self.assertTrue((after / guide).is_file())
            self.assertFalse((standalone / guide).exists())
        for repo in (after, standalone):
            self.assertEqual((repo / "clients/browser/source.ts").read_text(), "committed\n")
            self.assertEqual([p.name for p in (repo / "clients/browser").iterdir()], ["source.ts"])
            for excluded in ("research", "tribute", "new-lab", ".github", "crates/demo/private"):
                self.assertFalse((repo / excluded).exists())

    def test_audit_failure_leaves_destination_untouched(self):
        output = self.root / "candidate"
        (self.lab / "clients/browser/data.dat").write_text("excluded payload")
        self.commit()
        with self.assertRaisesRegex(ValueError, "FORBIDDEN_SUFFIX"):
            public.export(self.lab, output)
        self.assertFalse(output.exists())

    def test_unreviewed_pages_workflow_cannot_be_added(self):
        output = self.root / "candidate"
        with self.assertRaisesRegex(ValueError, "reviewed public workflow"):
            public.export(self.lab, output, pages_workflow=self.lab / ".github/workflows/site.yml")
        self.assertFalse(output.exists())

    def test_unreviewed_desktop_workflow_cannot_be_added(self):
        output = self.root / "candidate"
        with self.assertRaisesRegex(ValueError, "reviewed public workflow"):
            public.export(self.lab, output, desktop_workflow=self.lab / ".github/workflows/site.yml")
        self.assertFalse(output.exists())

    def test_explicit_desktop_and_pages_workflows(self):
        output = self.root / "candidate"
        source = Path(__file__).resolve().parents[2]
        pages, desktop = public.PAGES_WORKFLOW, public.DESKTOP_WORKFLOW
        public.export(self.lab, output, pages_workflow=source / pages, desktop_workflow=source / desktop)
        self.assertEqual({p.relative_to(output) for p in (output / pages.parent).iterdir()}, {pages, desktop})
        for path in (pages, desktop):
            self.assertEqual((output / path).read_bytes(), (source / path).read_bytes())

    def test_refuses_existing_checkout(self):
        output = self.root / "existing"
        output.mkdir()
        (output / "local").write_text("keep")
        with self.assertRaisesRegex(ValueError, "empty directory"):
            public.export(self.lab, output)
        self.assertEqual((output / "local").read_text(), "keep")


if __name__ == "__main__":
    unittest.main()
