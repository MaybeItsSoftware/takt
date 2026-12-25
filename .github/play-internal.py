#!/usr/bin/env python3
"""Google Play, INTERNAL TESTING track only. Standard library only.

  play-internal.py next-code <package> <floor> [reserved last digits, e.g. 01] [ignore codes from here up]
  play-internal.py upload <package> <bundle.aab> <expected versionCode>

PLAY_TOKEN is a short-lived access token from Workload Identity Federation; there is no key file.
The track is fixed below on purpose. The account behind the token cannot release to production.
"""
import json, os, sys, urllib.error, urllib.parse, urllib.request

TRACK = "internal"
API = "https://androidpublisher.googleapis.com/androidpublisher/v3/applications/"
UPLOAD = "https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications/"


def call(method, url, body=None, headers=None, timeout=120):
    data = json.dumps(body).encode() if isinstance(body, dict) else body
    h = {"Authorization": "Bearer " + os.environ["PLAY_TOKEN"], "Content-Type": "application/json"}
    h.update(headers or {})
    try:
        with urllib.request.urlopen(urllib.request.Request(url, data, h, method=method), timeout=timeout) as r:
            raw = r.read()
            return json.loads(raw) if raw else {}
    except urllib.error.HTTPError as e:
        sys.exit(f"::error::Play said {e.code} to {method} {url.split('/applications/')[1]}: {e.read().decode(errors='replace')[:1500]}")


def main():
    cmd, package = sys.argv[1], urllib.parse.quote(sys.argv[2])
    base = API + package + "/edits"
    edit = call("POST", base, {})["id"]
    if cmd == "next-code":
        floor, reserved = int(sys.argv[3]), sys.argv[4] if len(sys.argv) > 4 else ""
        ceiling = int(sys.argv[5]) if len(sys.argv) > 5 else 2100000001
        stuck = []
        used = [b["versionCode"] for b in call("GET", f"{base}/{edit}/bundles").get("bundles", [])]
        used += [a["versionCode"] for a in call("GET", f"{base}/{edit}/apks").get("apks", [])]
        for t in call("GET", f"{base}/{edit}/tracks").get("tracks", []):
            here = [int(c) for r in t.get("releases", []) for c in r.get("versionCodes", [])]
            used += here
            if t["track"] == TRACK:
                stuck = [c for c in here if c >= ceiling]
        call("DELETE", f"{base}/{edit}")
        if stuck:
            sys.exit(f"::error::internal testing holds {stuck}, from the watch range. Play refuses any lower number "
                     "there, so this build could not be released. Nothing built")
        # A watch app shares the package but may number its builds in a range of its own.
        top = max((c for c in used if c < ceiling), default=0)
        code = floor
        if floor <= top:
            code = top + 1
            while str(code)[-1] in reserved:
                code += 1
        if code > 2 * floor + 1000:
            sys.exit(f"::error::Play's highest versionCode {top} is far above this app's own {floor}: another range? Nothing built")
        print(f"highest on Play {top}, this build {code}", file=sys.stderr)
        print(code)
    elif cmd == "upload":
        path, want = sys.argv[3], int(sys.argv[4])
        with open(path, "rb") as f:
            got = call("POST", f"{UPLOAD}{package}/edits/{edit}/bundles?uploadType=media", f,
                       {"Content-Type": "application/octet-stream", "Content-Length": str(os.path.getsize(path))}, 900)["versionCode"]
        if got != want:
            sys.exit(f"::error::bundle has versionCode {got}, expected {want}; nothing published")
        call("PUT", f"{base}/{edit}/tracks/{TRACK}",
             {"track": TRACK, "releases": [{"versionCodes": [str(got)], "status": "completed"}]})
        # Never cancel or resubmit a review that is already under way: stop instead.
        call("POST", f"{base}/{edit}:commit?changesInReviewBehavior=ERROR_IF_IN_REVIEW", b"")
        check = call("POST", base, {})["id"]
        live = call("GET", f"{base}/{check}/tracks/{TRACK}")
        call("DELETE", f"{base}/{check}")
        now = [(r.get("status"), r.get("versionCodes")) for r in live.get("releases", [])]
        print(f"{TRACK} track now: {now}")
        if not any(s == "completed" and str(got) in (c or []) for s, c in now):
            sys.exit("::error::Play accepted the upload but it is not on the internal track")
        if os.environ.get("GITHUB_STEP_SUMMARY"):
            with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as f:
                f.write(f"On internal testing: {sys.argv[2]} versionCode {got}\n")
    else:
        sys.exit(__doc__)


main()
