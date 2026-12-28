"""Loopback GitHub fixture for driven-GUI verification.

Unlike tests/github_fixture.py (101 repos, no clone_url), this serves a
small repo list whose clone_url points at local git origins so a real
backup can be driven end-to-end through the GUI without network access
or a real GitHub account.

Usage: python3 tests/gui_fixture.py <origins_dir> [port]
Repos are <origins_dir>/demo-repo-0 .. demo-repo-2 (git repositories).
Auth token: fixture-session (same as the other fixtures).
"""
import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlsplit

ORIGINS = Path(sys.argv[1]).resolve()
PORT = int(sys.argv[2]) if len(sys.argv) > 2 else 18080
NAMES = ["demo-repo-0", "demo-repo-1", "demo-repo-2"]


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, body):
        payload = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def do_GET(self):
        if self.headers.get("Authorization") != "Bearer fixture-session":
            return self.reply(401, {"message": "Bad credentials"})
        path = urlsplit(self.path).path
        if path == "/user":
            return self.reply(200, {"login": "fixture"})
        if path == "/user/repos":
            if "page=1" not in self.path:
                return self.reply(200, [])
            return self.reply(200, [
                {
                    "id": 100 + i,
                    "name": name,
                    "full_name": f"fixture/{name}",
                    "owner": {"login": "fixture"},
                    "clone_url": str(ORIGINS / name),
                    "html_url": f"https://github.invalid/fixture/{name}",
                    "forks_count": i,
                    "stargazers_count": 1,
                    "size": 4,
                    "language": "Rust",
                    "private": i == 2,
                    "description": f"Driven GUI fixture repo {i}",
                    "updated_at": "2026-01-01",
                    "pushed_at": "2026-01-01",
                    "topics": ["demo"],
                    "license": {"spdx_id": "MIT"},
                }
                for i, name in enumerate(NAMES)
            ])
        if path in ("/user/orgs", "/users/fixture/events"):
            return self.reply(200, [])
        self.reply(404, {})


if __name__ == "__main__":
    print(f"gui-fixture listening on 127.0.0.1:{PORT}, origins={ORIGINS}", flush=True)
    ThreadingHTTPServer(("127.0.0.1", PORT), Handler).serve_forever()
