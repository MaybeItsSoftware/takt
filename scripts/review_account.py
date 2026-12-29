#!/usr/bin/env python3
"""The server half of scripts/review_account.sh: runs ON the Takt server.

Creates (or resets the password of) the App Review account on Takt's own auth
server (GoTrue, auth.takt), gives it Takt Sync as a `comp` entitlement, then
signs in with the password and asks the sync server what the account has.

The GoTrue secret is read from the server's `.env`, used to mint a 60-second
service_role token, and never printed. Run it through the shell wrapper,
which sends this file over SSH with the settings in the environment:

    REVIEW_EMAIL     the account
    REVIEW_PASSWORD  the password to set, or to verify with REVIEW_MODE=check
    REVIEW_MODE      "set" (default) or "check", which changes nothing
"""
import base64
import hashlib
import hmac
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

AUTH = "https://auth.takt.maybeitssoftware.co.uk/auth/v1"
API = "https://api.takt.maybeitssoftware.co.uk"

FIND = """
SELECT u.id, coalesce(u.raw_app_meta_data->>'providers', ''), coalesce(e.source, '')
FROM auth.users u LEFT JOIN sync.entitlements e ON e.account_id = u.id
WHERE lower(u.email) = lower(:'email') AND u.deleted_at IS NULL;
"""

# The same row as `billing::grant_comp` in the sync server writes.
GRANT = """
INSERT INTO sync.entitlements (account_id, active, expires_at, source, product)
VALUES (:'id', true, NULL, 'comp', NULL)
ON CONFLICT (account_id) DO UPDATE
  SET active = true, expires_at = NULL, source = 'comp', updated_at = now();
"""


class Failed(Exception):
    pass


def read_env(path):
    values = {}
    with open(path, encoding="utf-8") as file:
        for line in file:
            if "=" in line and not line.lstrip().startswith("#"):
                name, value = line.rstrip("\n").split("=", 1)
                values[name.strip()] = value.strip().strip("'\"")
    return values


def service_token(secret, now):
    def b64(data):
        return base64.urlsafe_b64encode(data).rstrip(b"=").decode()

    claims = {"role": "service_role", "aud": "authenticated", "iss": AUTH, "iat": now, "exp": now + 60}
    message = b64(b'{"alg":"HS256","typ":"JWT"}') + "." + b64(json.dumps(claims).encode())
    return message + "." + b64(hmac.new(secret.encode(), message.encode(), hashlib.sha256).digest())


class Server:
    """The real database and HTTP; the tests pass a stand-in."""

    def __init__(self, directory, container):
        self.env = read_env(os.path.join(directory, ".env"))
        self.container = container
        if not self.env.get("AUTH_JWT_SECRET"):
            raise Failed(f"no AUTH_JWT_SECRET in {directory}/.env")

    def charging(self):
        return self.env.get("REQUIRE_SUBSCRIPTION", "").lower() in ("1", "true", "yes", "on")

    def admin_token(self):
        return service_token(self.env["AUTH_JWT_SECRET"], int(time.time()))

    def sql(self, query, **variables):
        command = ["docker", "exec", "-i", self.container, "psql", "-U", "takt", "-d", "takt",
                   "-X", "-q", "-At", "-F", "|", "-v", "ON_ERROR_STOP=1"]
        for name, value in variables.items():
            command += ["-v", f"{name}={value}"]
        done = subprocess.run(command, input=query, capture_output=True, text=True)
        if done.returncode:
            raise Failed("database: " + done.stderr.strip())
        return [line.split("|") for line in done.stdout.splitlines() if line]

    def call(self, method, url, body=None, token=None):
        headers = {"Content-Type": "application/json", "User-Agent": "takt-review-account"}
        if token:
            headers["Authorization"] = "Bearer " + token
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(url, data, headers, method=method)
        try:
            with urllib.request.urlopen(request, timeout=40) as response:
                raw, status = response.read(), response.status
        except urllib.error.HTTPError as error:
            raw, status = error.read(), error.code
        try:
            return status, json.loads(raw or b"{}")
        except ValueError:
            return status, {}


def find(server, email):
    rows = server.sql(FIND, email=email)
    if len(rows) > 1:
        raise Failed(f"more than one account has {email}; sort that out by hand")
    return rows[0] if rows else None


def verify(server, email, password, account):
    """Signs in as the reviewer would and asks the sync server about Takt Sync."""
    status, session = server.call("POST", AUTH + "/token?grant_type=password",
                                  {"email": email, "password": password})
    token = session.get("access_token")
    if status != 200 or not token:
        raise Failed(f"sign-in with that password failed (HTTP {status})")
    try:
        # No device header, so this adds nothing to the account's device list.
        status, info = server.call("GET", API + "/v1/account", token=token)
        if status != 200 or info.get("accountId") != account:
            raise Failed(f"the sync server didn't answer for this account (HTTP {status})")
        if not (info.get("subscription") or {}).get("entitled"):
            raise Failed("the account signs in, but the sync server says it has no Takt Sync")
    finally:
        server.call("POST", AUTH + "/logout?scope=local", token=token)


def run(server, email, password, mode, say=print):
    if not re.fullmatch(r"[A-Za-z0-9._+-]+@[A-Za-z0-9.-]+", email):
        raise Failed("that doesn't look like an email address")
    if mode not in ("set", "check"):
        raise Failed(f"unknown mode {mode!r}")
    found = find(server, email)

    if mode == "check":
        if not found:
            raise Failed(f"there is no account for {email}")
        account, _, source = found
        say(f"{email} exists ({account}).")
        say("Takt Sync: comp." if source == "comp" else "Takt Sync: NOT comp.")
        if password:
            verify(server, email, password, account)
            say("Signed in with the password; the sync server reports Takt Sync.")
        else:
            say("Password not checked (none given).")
    else:
        if len(password) < 8:
            raise Failed("the password needs at least 8 characters")
        # A real person signs in with Apple or Google; never take over their account.
        if found and set(re.findall(r"[a-z]+", found[1])) - {"email"}:
            raise Failed(f"{email} signs in with Apple or Google, so it isn't a review account")
        body = {"email": email, "password": password, "email_confirm": True}
        if found:
            status, _ = server.call("PUT", f"{AUTH}/admin/users/{urllib.parse.quote(found[0])}",
                                    body, server.admin_token())
        else:
            status, _ = server.call("POST", AUTH + "/admin/users", body, server.admin_token())
        if status != 200:
            raise Failed(f"the auth server refused the account (HTTP {status})")
        say(f"{'Set the password of' if found else 'Created'} {email}.")
        found = find(server, email)
        if not found:
            raise Failed("the account isn't in the database after saving it")
        account = found[0]
        server.sql(GRANT, id=account)
        say("Gave it Takt Sync (comp).")
        verify(server, email, password, account)
        say("Signed in with the password; the sync server reports Takt Sync.")

    if not server.charging():
        say("Note: REQUIRE_SUBSCRIPTION is off on this server, so sync is free for every account.")


def main():
    try:
        server = Server(os.path.expanduser(os.environ.get("TAKT_DIR", "~/takt")),
                        os.environ.get("TAKT_DB_CONTAINER", "takt-db-1"))
        run(server, os.environ.get("REVIEW_EMAIL", ""), os.environ.get("REVIEW_PASSWORD", ""),
            os.environ.get("REVIEW_MODE", "set"))
    except (Failed, OSError) as error:
        print(f"Failed: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
