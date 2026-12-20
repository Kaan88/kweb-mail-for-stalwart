"""Tests for upstream_releases.py. Run: python3 -m unittest discover -s .github/scripts"""

import io
import json
import os
import tempfile
import unittest
from contextlib import redirect_stdout

import upstream_releases as ur

PROJECT = {"name": "Stalwart", "repo": "stalwartlabs/stalwart", "checked_up_to": "1.3.1", "checklist": ["JMAP mail"]}


def rel(tag, **kw):
    r = {
        "tag_name": tag,
        "name": kw.pop("name", tag),
        "draft": False,
        "prerelease": False,
        "published_at": "2026-12-21T10:00:00Z",
        "html_url": f"https://github.com/stalwartlabs/stalwart/releases/tag/{tag}",
        "body": "Notes",
    }
    r.update(kw)
    return r


class Versions(unittest.TestCase):
    def test_parse(self):
        self.assertEqual(ur.parse_version("v1.3.1"), (1, 3, 1))
        self.assertEqual(ur.parse_version("1.24.0"), (1, 24))
        self.assertEqual(ur.parse_version("1.24"), (1, 24))
        self.assertIsNone(ur.parse_version("Beta"))
        self.assertIsNone(ur.parse_version("v1.3.1-rc1"))

    def test_only_above_baseline_oldest_first(self):
        releases = [rel("v1.4.0"), rel("v1.3.1"), rel("v1.3.2"), rel("v1.2.4"), rel("v1.3.10")]
        got = [r["tag_name"] for r in ur.new_releases(PROJECT, releases)]
        self.assertEqual(got, ["v1.3.2", "v1.3.10", "v1.4.0"])

    def test_skips_drafts_prereleases_and_odd_tags(self):
        releases = [rel("v1.5.0", draft=True), rel("v1.5.1", prerelease=True), rel("Beta"), rel("v1.5.2")]
        with redirect_stdout(io.StringIO()):
            got = [r["tag_name"] for r in ur.new_releases(PROJECT, releases)]
        self.assertEqual(got, ["v1.5.2"])


class Duplicates(unittest.TestCase):
    def test_marker_or_title(self):
        r = rel("v1.3.2")
        self.assertFalse(ur.already_open(PROJECT, r, [{"title": "Something else", "body": None}]))
        self.assertTrue(ur.already_open(PROJECT, r, [{"title": "Renamed", "body": "x\n" + ur.marker(PROJECT["repo"], "v1.3.2")}]))
        self.assertTrue(ur.already_open(PROJECT, r, [{"title": "Upstream release: Stalwart 1.3.2", "body": ""}]))
        # Another project's marker for the same tag does not count.
        self.assertFalse(ur.already_open(PROJECT, r, [{"title": "x", "body": ur.marker("bulwarkmail/webmail", "v1.3.2")}]))


class Body(unittest.TestCase):
    def test_notes_are_fenced_and_inert(self):
        notes = "Thanks @someone, fixes #12\n```\ncode\n```\n<script>x</script> [link](https://evil.example)"
        body = ur.body_for(PROJECT, rel("v1.3.2", body=notes, name="1.3.2 [click](https://evil.example) @team"))
        fence = "````"
        self.assertIn(fence + "text\n" + notes + "\n" + fence, body)
        # Nothing from upstream outside the fence keeps Markdown or a mention.
        outside = body.split(fence + "text")[0]
        self.assertIn("- **Release:** `1.3.2 [click](https://evil.example) @team`", outside)
        body = ur.body_for(PROJECT, rel("v1.3.2", name="a `b` @c\n# d"))
        self.assertIn("- **Release:** `a 'b' @c # d`", body)
        self.assertIn("- [ ] JMAP mail", body)
        self.assertTrue(body.rstrip().endswith(ur.marker(PROJECT["repo"], "v1.3.2")))

    def test_long_notes_are_cut(self):
        body = ur.body_for(PROJECT, rel("v1.3.2", body="a" * 10000))
        self.assertIn("cut at 6,000 characters", body)
        self.assertNotIn("a" * 6001, body)

    def test_foreign_page_address_is_replaced(self):
        r = rel("v1.3.2", html_url="https://evil.example/stalwartlabs/stalwart/releases/tag/v1.3.2")
        self.assertEqual(ur.safe_release_url(PROJECT["repo"], r), "https://github.com/stalwartlabs/stalwart/releases/tag/v1.3.2")
        r = rel("v1.3.2")
        self.assertEqual(ur.safe_release_url(PROJECT["repo"], r), r["html_url"])


class Run(unittest.TestCase):
    def test_dry_run_from_files(self):
        with tempfile.TemporaryDirectory() as d:
            config = {"label": "upstream-release", "projects": [PROJECT]}
            with open(os.path.join(d, "config.json"), "w") as fh:
                json.dump(config, fh)
            with open(os.path.join(d, "stalwartlabs__stalwart.json"), "w") as fh:
                json.dump([rel(f"v1.3.{n}") for n in range(1, 10)], fh)
            out = io.StringIO()
            with redirect_stdout(out):
                code = ur.main(["--config", os.path.join(d, "config.json"), "--dry-run", "--releases-dir", d])
            self.assertEqual(code, 0)
            text = out.getvalue()
            self.assertIn("would open: Upstream release: Stalwart 1.3.2", text)
            self.assertIn("would open: Upstream release: Stalwart 1.3.6", text)
            self.assertNotIn("Stalwart 1.3.7\n", text)
            self.assertIn("3 more wait for the next run", text)


if __name__ == "__main__":
    unittest.main()
