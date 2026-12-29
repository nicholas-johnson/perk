"""Measure the production assets of the compiled examples without Node on PATH."""
from contextlib import contextmanager
from http.cookiejar import CookieJar
from pathlib import Path
import gzip
import json
import re
import subprocess
import sys
import tempfile
from urllib.parse import urljoin
from urllib.request import build_opener, HTTPCookieProcessor, ProxyHandler

BIN = Path(sys.argv[1]).resolve()


@contextmanager
def server(name):
    args = [BIN / name]
    if name != "test-pages":
        args.append("serve")
    args.append("127.0.0.1:0")
    # No installed tools or existing sessions in the server's environment.
    with tempfile.TemporaryDirectory() as cwd, subprocess.Popen(
        args, cwd=cwd, env={"PATH": cwd}, stdout=subprocess.PIPE, text=True
    ) as process:
        try:
            origin = process.stdout.readline().strip().split()[-1]
            assert origin.startswith("http://127.0.0.1:")
            client = build_opener(ProxyHandler({}), HTTPCookieProcessor(CookieJar()))

            def fetch(path, data=None):
                with client.open(origin + path, data, timeout=10) as response:
                    return response.read()

            yield fetch
        finally:
            process.terminate()
            process.wait(timeout=10)


def measure(fetch, path, max_js, max_json, *, navigation=False):
    html = fetch(path)
    if not max_js:
        assert b"<script" not in html, path
    pending = re.findall(rb'<script type="module" src="([^"]+)"', html)
    assert bool(pending) == bool(max_js), path
    assets = {}
    while pending:
        url = pending.pop()
        if url in assets:
            continue
        assert url.startswith(b"/_perk/assets/"), url
        body = assets[url] = fetch(url.decode())
        assert b"__rkDev" not in body
        for dep in re.findall(rb'^import .*?from "([.]/[^"]+)"', body, re.M):
            pending.append(urljoin(url, dep))
    payload = re.search(rb'id="perk-payload">(.*?)</script>', html, re.S)
    raw = payload.group(1) if payload else b""
    if max_json:
        sources = json.loads(raw)["s"]
        if path in ("/account", "/account/profile"):
            assert sources == {"account": {"displayName": "Alice Liddell"}}
        elif path == "/components":
            assert sources == {"note": {"text": ""}}
        elif path == "/shipping":
            assert sources == {"shipping": {"stock": 7}}
        elif path == "/notifications":
            assert sources == {"account": {"displayName": "Alice Liddell"}, "preferences": {"days": 7}}
        elif path == "/editor":
            records = sources["records"]
            assert set(records) == {"heading", "items"}
            assert len(records["items"]) == 3
            assert all(set(row) == {"id", "title"} for row in records["items"])
        elif path == "/quantity":
            assert sources == {"samples": {"nothing": None, "zero": 0, "empty": ""}}
    assert any(b"/forms." in url for url in assets) == (path == "/account/profile"), path
    assert any(b"/navigation." in url for url in assets) == navigation, path
    js = sum(map(len, assets.values()))
    compressed = sum(len(gzip.compress(body, compresslevel=6)) for body in assets.values())
    print(f"{path}: JS {js} B, gzip {compressed} B, handoff {len(raw)} B")
    assert js <= max_js and len(raw) <= max_json, f"Review {path} budget ({max_js} JS, {max_json} handoff)"
    return html


with server("test-pages") as fetch:
    assert b"Counter" in measure(fetch, "/counter", 10070, 0)
    measure(fetch, "/patch", 7000, 0)
    measure(fetch, "/list-client", 13106, 0)
    measure(fetch, "/receipt", 0, 0)
    measure(fetch, "/editor", 21800, 135)
    measure(fetch, "/shipping", 7293, 30)
    measure(fetch, "/quantity", 13299, 54)
with server("hello") as fetch:
    measure(fetch, "/", 10934, 0)
with server("account-demo") as fetch:
    measure(fetch, "/article", 0, 0)
    login = measure(fetch, "/login", 0, 0)
    token = re.search(rb'name="_csrf" value="([a-f0-9]+)"', login).group(1)
    fetch("/login", b"user=alice&_csrf=" + token)
    # Private screens include the browser module lifecycle and share one
    # dynamically imported sign-out listener. Budget its bytes separately.
    assert len(fetch("/session.js")) <= 1300
    assert b"Alice Liddell" in measure(fetch, "/account", 16700, 123)
    measure(fetch, "/notifications", 13458, 74)
    measure(fetch, "/account/profile", 18111, 49)
with server("navigation-demo") as fetch:
    measure(fetch, "/components", 7495, 26)
    measure(fetch, "/catalogue", 0, 0)
    measure(fetch, "/book/new", 0, 0)
    # Reactive paths add 869 bytes to navigation and 1,083 to history.
    measure(fetch, "/preview", 8324, 0, navigation=True)
    measure(fetch, "/mail/1", 21114, 0, navigation=True)
    measure(fetch, "/book/42/", 18073, 0, navigation=True)
    measure(fetch, "/listen/1", 22475, 0, navigation=True)
    # The comments module is loaded separately, only when its region exists.
    measure(fetch, "/discussion/1", 22152, 0, navigation=True)
    assert len(fetch("/reader-comments.js")) <= 500
    measure(fetch, "/", 22549, 0, navigation=True)
with server("streaming-demo") as fetch:
    for path in ["/buffered", "/streaming", "/failure"]:
        assert b"End of activity" in measure(fetch, path, 0, 0)
    measure(fetch, "/client", 8506, 0)
    parallel = fetch("/parallel")
    scripts = re.findall(rb'<script async src="(/_perk/assets/parallel[.][a-f0-9]+[.]js)"', parallel)
    assert len(scripts) == parallel.count(b"<script") == 1
    helper = fetch(scripts[0].decode())
    assert 0 < len(helper) <= 512, "Review the parallel streaming helper budget"
    print(f"/parallel: JS {len(helper)} B, gzip {len(gzip.compress(helper, compresslevel=6))} B")
