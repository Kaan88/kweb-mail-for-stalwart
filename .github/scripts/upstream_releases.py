#!/usr/bin/env python3
"""Open one issue for each new release of the upstream projects the app follows.

Reads .github/upstream-releases.json. For each project it lists the published releases
(drafts and pre-releases are skipped), keeps those whose version is above `checked_up_to`,
and opens an issue for each one that has no issue yet. A release has one when any issue,
open or closed, carries the release's marker comment or has the same title, so a closed,
renamed or unlabelled issue is never opened again.

Release text is data: it goes into the issue only inside a code fence, so a mention or an
issue reference in upstream notes pings nobody and links nothing. Nothing from a release
reaches a shell.

Standard library only. Environment: GITHUB_TOKEN, GITHUB_REPOSITORY (owner/name).
--dry-run prints what would be opened and writes nothing. --releases-dir DIR reads each
project's releases from DIR/<owner>__<repo>.json instead of the API (for tests).
"""

import argparse
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request

API = "https://api.github.com"
NOTES_LIMIT = 6000
# A run never opens more than this many issues for one project, so a wrong baseline
# cannot flood the tracker; the rest come on the next runs.
MAX_PER_PROJECT = 5
VERSION = re.compile(r"^v?(\d+(?:\.\d+)*)$")


def parse_version(tag):
    """'v1.3.1' -> (1, 3, 1); None for tags that are not plain versions ('Beta')."""
    m = VERSION.match((tag or "").strip())
    if not m:
        return None
    parts = [int(p) for p in m.group(1).split(".")]
    while len(parts) > 1 and parts[-1] == 0:
        parts.pop()
    return tuple(parts)


def marker(repo, tag):
    return f"<!-- upstream-release: {repo}@{tag} -->"


def title_for(project, release):
    return f"Upstream release: {project['name']} {release['tag_name'].lstrip('v')}"


def fence(text):
    """A code fence longer than any backtick run inside the text."""
    longest = max((len(m) for m in re.findall(r"`+", text)), default=0)
    return "`" * max(3, longest + 1)


def trim_notes(text):
    text = (text or "").replace("\r\n", "\n").strip()
    if not text:
        return "(The release has no notes.)", False
    if len(text) <= NOTES_LIMIT:
        return text, False
    return text[:NOTES_LIMIT].rstrip() + "\n…", True


def safe_release_url(repo, release):
    """The release page, only when it is the project's own page on github.com."""
    url = release.get("html_url") or ""
    prefix = f"https://github.com/{repo}/releases/"
    if url.lower().startswith(prefix.lower()) and not any(c in url for c in " <>()[]\"'`\n"):
        return url
    tag = urllib.parse.quote(release["tag_name"], safe="")
    return f"https://github.com/{repo}/releases/tag/{tag}"


def plain(text):
    """A one-line value from upstream as a code span: no Markdown, link or mention."""
    text = re.sub(r"\s+", " ", (text or "").replace("`", "'")).strip()[:200]
    return f"`{text}`" if text else "unknown"


def body_for(project, release):
    repo = project["repo"]
    notes, cut = trim_notes(release.get("body"))
    f = fence(notes)
    lines = [
        f"{project['name']} published a new release. Check whether the app needs a change.",
        "",
        f"- **Release:** {plain(release.get('name') or release['tag_name'])}",
        f"- **Tag:** {plain(release['tag_name'])}",
        f"- **Published:** {plain((release.get('published_at') or '')[:10])}",
        f"- **Page:** {safe_release_url(repo, release)}",
        "",
        "## What to check",
        "",
    ]
    lines += [f"- [ ] {item}" for item in project.get("checklist", [])]
    lines += [
        "- [ ] Suggest to the owner what is useful within the app's present scope, no company features (docs/rules/releases.md)",
        "- [ ] Write what was found in docs/history/filters-and-upstream.md (and `dev/notes/` where probed), what is left in PLAN.md, then close this issue",
        "",
        "## Release notes",
        "",
        "Copied as plain text" + (", cut at 6,000 characters" if cut else "") + ". The page has them formatted.",
        "",
        f + "text",
        notes,
        f,
        "",
        marker(repo, release["tag_name"]),
        "",
    ]
    return "\n".join(lines)


def new_releases(project, releases):
    """Published, non-pre-release releases above the baseline, oldest first."""
    baseline = parse_version(project["checked_up_to"])
    out = []
    for r in releases:
        if r.get("draft") or r.get("prerelease"):
            continue
        v = parse_version(r.get("tag_name"))
        if v is None:
            print(f"  skip {r.get('tag_name')!r}: not a version number")
            continue
        if baseline is not None and v <= baseline:
            continue
        out.append((v, r))
    out.sort(key=lambda x: x[0])
    return [r for _, r in out]


def already_open(project, release, issues):
    m = marker(project["repo"], release["tag_name"])
    t = title_for(project, release)
    return any(m in (i.get("body") or "") or i.get("title") == t for i in issues)


class GitHub:
    def __init__(self, token):
        self.token = token

    def request(self, method, path, data=None):
        req = urllib.request.Request(API + path, method=method)
        req.add_header("Accept", "application/vnd.github+json")
        req.add_header("X-GitHub-Api-Version", "2022-11-28")
        req.add_header("User-Agent", "kweb-mail-upstream-releases")
        if self.token:
            req.add_header("Authorization", f"Bearer {self.token}")
        payload = None
        if data is not None:
            payload = json.dumps(data).encode()
            req.add_header("Content-Type", "application/json")
        with urllib.request.urlopen(req, payload, timeout=30) as resp:
            raw = resp.read()
        return json.loads(raw) if raw else None

    def pages(self, path, limit=10):
        sep = "&" if "?" in path else "?"
        for page in range(1, limit + 1):
            items = self.request("GET", f"{path}{sep}per_page=100&page={page}")
            yield from items
            if len(items) < 100:
                return

    def releases(self, repo):
        # The newest 100 are plenty for a daily run.
        return self.request("GET", f"/repos/{repo}/releases?per_page=100")

    def all_issues(self, repo):
        # Every issue, open or closed, with or without the label (someone may take it
        # off). Pull requests come back from this list too; they never match.
        return list(self.pages(f"/repos/{repo}/issues?state=all"))

    def ensure_label(self, repo, label):
        try:
            self.request("GET", f"/repos/{repo}/labels/{urllib.parse.quote(label, safe='')}")
        except urllib.error.HTTPError as e:
            if e.code != 404:
                raise
            self.request(
                "POST",
                f"/repos/{repo}/labels",
                {"name": label, "color": "c5def5", "description": "A new upstream release to check"},
            )

    def create_issue(self, repo, title, body, label):
        return self.request("POST", f"/repos/{repo}/issues", {"title": title, "body": body, "labels": [label]})


def load_fixture(directory, repo):
    path = os.path.join(directory, repo.replace("/", "__") + ".json")
    with open(path, encoding="utf-8") as fh:
        return json.load(fh)


def main(argv=None):
    ap = argparse.ArgumentParser()
    ap.add_argument("--config", default=os.path.join(os.path.dirname(__file__), "..", "upstream-releases.json"))
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--releases-dir")
    args = ap.parse_args(argv)

    with open(args.config, encoding="utf-8") as fh:
        config = json.load(fh)
    label = config["label"]
    here = os.environ.get("GITHUB_REPOSITORY", "")
    gh = GitHub(os.environ.get("GITHUB_TOKEN"))

    issues = []
    if here and not args.releases_dir:
        issues = gh.all_issues(here)
    elif not args.dry_run:
        print("GITHUB_REPOSITORY is not set", file=sys.stderr)
        return 2

    failed = False
    label_ready = False
    for project in config["projects"]:
        repo = project["repo"]
        print(f"{project['name']} ({repo}), checked up to {project['checked_up_to']}")
        try:
            releases = load_fixture(args.releases_dir, repo) if args.releases_dir else gh.releases(repo)
        except (urllib.error.URLError, OSError, ValueError) as e:
            print(f"  could not read releases: {e}", file=sys.stderr)
            failed = True
            continue
        todo = [r for r in new_releases(project, releases) if not already_open(project, r, issues)]
        if not todo:
            print("  nothing new")
        for release in todo[:MAX_PER_PROJECT]:
            title = title_for(project, release)
            body = body_for(project, release)
            if args.dry_run:
                print(f"  would open: {title}")
                print("    " + body.replace("\n", "\n    "))
                continue
            try:
                if not label_ready:
                    gh.ensure_label(here, label)
                    label_ready = True
                issue = gh.create_issue(here, title, body, label)
                issues.append(issue)
                print(f"  opened #{issue['number']}: {title}")
            except urllib.error.URLError as e:
                print(f"  could not open {title!r}: {e}", file=sys.stderr)
                failed = True
        if len(todo) > MAX_PER_PROJECT:
            print(f"  {len(todo) - MAX_PER_PROJECT} more wait for the next run")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
