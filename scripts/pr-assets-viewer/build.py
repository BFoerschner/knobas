#!/usr/bin/env python3
"""Viewer for every pr-assets/* branch: its tickets, its PRs, its screenshots.

  python3 build.py serve [port] [--no-open] [--all]   live: every load re-lists pr-assets/*, so new branches appear
  python3 build.py [out.html] [--all]                 one static snapshot

Shows the 20 newest branches by commit date; --all shows every one.
All GitHub reads go through a handful of batched GraphQL queries, not one `gh` call per branch, ticket and PR.

Needs `gh` logged in. Repo BFoerschner/knobas.
"""
import json, re, subprocess, sys, threading, time, webbrowser
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

REPO = "BFoerschner/knobas"
OWNER, NAME = REPO.split("/")
HERE = Path(__file__).resolve().parent
LIMIT = 20  # newest branches shown; `--all` lifts it
BATCH = 50  # aliases per GraphQL query


def gh(*args):
    r = subprocess.run(["gh", *args], capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"gh {' '.join(args)}: {r.stderr.strip()}")
    return json.loads(r.stdout) if r.stdout.strip() else None


def graphql(query, **vars):
    args = ["api", "graphql", "-f", f"query={query}"]
    for k, v in vars.items():
        args += ["-f", f"{k}={v}"]
    return gh(*args)["data"]


def batched(body_for, keys):
    """One aliased repository query per BATCH keys; returns {key: node}."""
    keys, out = list(keys), {}
    def run(chunk):
        fields = "\n".join(f"k{i}: {body_for(k)}" for i, k in enumerate(chunk))
        repo = graphql(f'query {{ repository(owner: "{OWNER}", name: "{NAME}") {{ {fields} }} }}')["repository"]
        return {k: repo[f"k{i}"] for i, k in enumerate(chunk)}
    chunks = [keys[i:i + BATCH] for i in range(0, len(keys), BATCH)]
    with ThreadPoolExecutor(4) as ex:
        for part in ex.map(run, chunks):
            out.update(part)
    return out


# GitHub's TAG_COMMIT_DATE order on branches is wrong, so list every ref with its date and sort here.
REFS_QUERY = """
query($owner: String!, $name: String!, $after: String) {
  repository(owner: $owner, name: $name) {
    refs(refPrefix: "refs/heads/pr-assets/", first: 100, after: $after) {
      nodes { name target { oid ... on Commit { committedDate } } }
      pageInfo { hasNextPage endCursor }
    }
  }
}"""


def newest_refs(limit):
    """pr-assets/* refs as (name, sha), newest commit first, at most `limit` (None: all)."""
    nodes, after = [], None
    while True:
        vars = {"owner": OWNER, "name": NAME}
        if after:
            vars["after"] = after
        page = graphql(REFS_QUERY, **vars)["repository"]["refs"]
        nodes += page["nodes"]
        if not page["pageInfo"]["hasNextPage"]:
            break
        after = page["pageInfo"]["endCursor"]
    nodes.sort(key=lambda r: r["target"].get("committedDate") or "", reverse=True)
    return [(r["name"], r["target"]["oid"]) for r in nodes[:limit]]


TREE = "entries { path type object { ... on Tree { entries { path type object { ... on Tree { entries { path type } } } } } } }"


def blobs(entries):
    for e in entries or []:
        if e["type"] == "blob":
            yield e["path"]
        elif e["type"] == "tree":
            yield from blobs((e.get("object") or {}).get("entries"))


COMMIT_CACHE = Path.home() / ".cache" / "knobas-pr-assets" / "commits.json"


def commits(shas):
    """Message, date and tree per commit. A commit never changes, so each is read from GitHub once."""
    try:
        cache = json.loads(COMMIT_CACHE.read_text())
    except (OSError, ValueError):
        cache = {}
    missing = [s for s in shas if s not in cache]
    if missing:
        cache.update(batched(lambda sha: f'object(oid: "{sha}") {{ ... on Commit {{ message committedDate tree {{ {TREE} }} }} }}', missing))
        try:
            COMMIT_CACHE.parent.mkdir(parents=True, exist_ok=True)
            COMMIT_CACHE.write_text(json.dumps(cache))
        except OSError:
            pass
    return {s: cache[s] for s in shas}


ITEM = """issueOrPullRequest(number: %d) {
  __typename
  ... on Issue { number title state url body labels(first: 20) { nodes { name } }
    comments(first: 100) { nodes { author { login } body createdAt } }
    closedByPullRequestsReferences(first: 20, includeClosedPrs: true) { nodes { number } } }
  ... on PullRequest { number title state url body headRefName isDraft mergedAt
    closingIssuesReferences(first: 50) { nodes { number } } }
}"""


def flat(node):
    """GraphQL connections ({nodes: [...]}) to plain lists, as `gh ... --json` gave them."""
    return {k: (v["nodes"] if isinstance(v, dict) and "nodes" in v else v) for k, v in node.items()}


class Store:
    """Tickets and PRs by number, fetched in batches."""

    def __init__(self):
        self.issues, self.prs = {}, {}

    def load(self, numbers):
        todo = {n for n in numbers if n not in self.issues and n not in self.prs}
        for n, node in batched(lambda n: ITEM % n, sorted(todo)).items():
            if node and node["__typename"] == "PullRequest":
                self.prs[n] = flat(node)
                self.issues[n] = None  # a PR number is no ticket
            else:
                self.issues[n] = flat(node) if node else None


def gather():
    store = Store()
    with ThreadPoolExecutor(2) as ex:
        recent_f = ex.submit(gh, "pr", "list", "-R", REPO, "--state", "all", "--limit", "300", "--json", "number,headRefName,body")
        refs = newest_refs(LIMIT)
        info = commits([sha for _, sha in refs])
        recent = recent_f.result()

    branches = []
    for name, sha in refs:
        c = info[sha]
        msg = c["message"].strip()
        tickets = []
        for n in re.findall(r"issue-(\d+)", name) + re.findall(r"#(\d+)", msg):
            if int(n) not in tickets:
                tickets.append(int(n))
        # The branch's own PRs: same head name, or a body embedding this commit.
        own = sorted({p["number"] for p in recent
                      if p["headRefName"] == name or p["headRefName"].endswith("/" + name) or sha in (p["body"] or "")})
        branches.append({"name": name, "sha": sha, "date": c["committedDate"], "message": msg,
                         "files": [{"path": f, "url": f"https://raw.githubusercontent.com/{REPO}/{sha}/{f}"}
                                   for f in sorted(blobs(c["tree"]["entries"]))],
                         "tickets": tickets, "own": own})

    # Round 1: tickets named by branch or message, and the own PRs.
    store.load({n for b in branches for n in b["tickets"] + b["own"]})
    # Round 2: PRs that close those tickets; round 3: tickets those own PRs close.
    for b in branches:
        prs = list(b["own"])
        for t in b["tickets"]:
            for p in (store.issues.get(t) or {}).get("closedByPullRequestsReferences", []):
                if p["number"] not in prs:
                    prs.append(p["number"])
        b["prs"] = prs
    store.load({n for b in branches for n in b["prs"]})
    for b in branches:
        for p in b["own"]:
            for c in (store.prs.get(p) or {}).get("closingIssuesReferences", []):
                if c["number"] not in b["tickets"]:
                    b["tickets"].append(c["number"])
    store.load({n for b in branches for n in b["tickets"]})

    for b in branches:
        b["tickets"] = [t for t in b["tickets"] if store.issues.get(t)]
        b["prs"] = [p for p in b.pop("prs") if p in store.prs]
        del b["own"]
    branches.sort(key=lambda b: b["date"], reverse=True)
    used = {n for b in branches for n in b["tickets"]}, {n for b in branches for n in b["prs"]}
    return {
        "repo": REPO,
        "generated": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "branches": branches,
        "issues": {n: v for n, v in store.issues.items() if v and n in used[0]},
        "prs": {n: v for n, v in store.prs.items() if n in used[1]},
    }


_cache = {"at": 0.0, "data": None, "refreshing": False}
_cache_lock = threading.Lock()


def _refresh(since=None):
    """Gather afresh, unless another gather finished after `since` while this one waited for the lock."""
    with _cache_lock:
        if since is not None and _cache["data"] is not None and _cache["at"] > since:
            return _cache["data"]
        data = gather()
        _cache.update(data=data, at=time.time())
        return data


def _refresh_in_background():
    def run():
        try:
            _refresh()
        except Exception as e:
            print(f"background refresh failed: {e}", file=sys.stderr, flush=True)
        finally:
            _cache["refreshing"] = False
    if not _cache["refreshing"]:
        _cache["refreshing"] = True
        threading.Thread(target=run, daemon=True).start()


def cached(force=False, ttl=60):
    """Stale data at once, refreshed behind it; only a forced refresh or a cold start waits for GitHub."""
    if force:
        return _refresh()
    if _cache["data"] is None:
        return _refresh(since=0.0)  # the startup warm-up may already be on it
    if time.time() - _cache["at"] > ttl:
        _refresh_in_background()
    return _cache["data"]


class Handler(BaseHTTPRequestHandler):
    def _send(self, code, body, ctype):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path, _, query = self.path.partition("?")
        if path == "/":
            self._send(200, (HERE / "template.html").read_bytes(), "text/html; charset=utf-8")
        elif path == "/data.json":
            try:
                self._send(200, json.dumps(cached(force="refresh" in query)).encode(), "application/json")
            except Exception as e:  # gh failed: the page shows the message
                self._send(502, str(e).encode(), "text/plain; charset=utf-8")
        else:
            self._send(404, b"not found", "text/plain")

    def log_message(self, *a):
        pass


def main():
    global LIMIT
    args = sys.argv[1:]
    if "--all" in args:
        LIMIT = None
        args = [a for a in args if a != "--all"]
    if args[:1] == ["serve"]:
        rest = [a for a in args[1:] if a != "--no-open"]
        port = int(rest[0]) if rest else 8765
        url = f"http://127.0.0.1:{port}/"
        srv = ThreadingHTTPServer(("127.0.0.1", port), Handler)
        print(f"pr-assets viewer on {url}  (Ctrl-C to stop)", flush=True)
        _refresh_in_background()  # warm the data before the first page load
        if "--no-open" not in args:
            webbrowser.open(url)
        srv.serve_forever()
        return
    out = Path(args[0]) if args else HERE / "pr-assets.html"
    data = gather()
    payload = json.dumps(data).replace("</", "<\\/")
    out.write_text((HERE / "template.html").read_text().replace("/*__DATA__*/null", payload))
    print(f"{out}  ({len(data['branches'])} branches, {len(data['issues'])} tickets, {len(data['prs'])} PRs)")


if __name__ == "__main__":
    main()
