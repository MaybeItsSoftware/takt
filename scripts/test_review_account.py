#!/usr/bin/env python3
"""scripts/review_account.{sh,py} against a stand-in server: no network.

    python3 -I -m unittest discover -s scripts -p 'test_review_account.py'
"""
import base64
import hashlib
import hmac
import json
import os
import pathlib
import subprocess
import tempfile
import unittest

import importlib.util

HERE = pathlib.Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("review_account", HERE / "review_account.py")
review = importlib.util.module_from_spec(spec)
spec.loader.exec_module(review)

EMAIL = "appreview@example.com"
PASSWORD = "not-a-real-password"
ID = "11111111-2222-3333-4444-555555555555"


class FakeServer:
    def __init__(self, account=None, providers='["email"]', source="", entitled=None, charging=False):
        self.row = [account, providers, source] if account else None
        self.entitled, self.is_charging = entitled, charging
        self.calls, self.writes = [], []

    def charging(self):
        return self.is_charging

    def admin_token(self):
        return "admin"

    def sql(self, query, **variables):
        if query == review.FIND:
            return [list(self.row)] if self.row else []
        self.writes.append(variables)
        self.row[2] = "comp"
        return []

    def call(self, method, url, body=None, token=None):
        path = url.replace(review.AUTH, "auth").replace(review.API, "api")
        self.calls.append((method, path, token))
        if path == "auth/admin/users":
            self.row = [ID, '["email"]', ""]
        if path.startswith("auth/token"):
            return 200, {"access_token": "user"}
        if path == "api/v1/account":
            entitled = self.row[2] == "comp" if self.entitled is None else self.entitled
            return 200, {"accountId": self.row[0], "subscription": {"entitled": entitled}}
        return 200, {}


def run(server, mode="set", password=PASSWORD, email=EMAIL):
    said = []
    review.run(server, email, password, mode, said.append)
    return "\n".join(said)


class ReviewAccount(unittest.TestCase):
    def test_creates_grants_and_verifies(self):
        server = FakeServer()
        said = run(server)
        self.assertEqual(
            [(m, p) for m, p, _ in server.calls],
            [("POST", "auth/admin/users"), ("POST", "auth/token?grant_type=password"),
             ("GET", "api/v1/account"), ("POST", "auth/logout?scope=local")])
        self.assertEqual(server.writes, [{"id": ID}])
        self.assertIn("Created", said)
        self.assertNotIn(PASSWORD, said)

    def test_resets_an_existing_account(self):
        server = FakeServer(account=ID)
        self.assertIn("Set the password", run(server))
        self.assertEqual(server.calls[0][:2], ("PUT", f"auth/admin/users/{ID}"))

    def test_leaves_a_persons_apple_account_alone(self):
        server = FakeServer(account=ID, providers='["apple", "email"]')
        with self.assertRaises(review.Failed):
            run(server)
        self.assertEqual((server.calls, server.writes), ([], []))

    def test_check_changes_nothing(self):
        server = FakeServer(account=ID, source="comp")
        said = run(server, mode="check", password="")
        self.assertEqual((server.calls, server.writes), ([], []))
        self.assertIn("Takt Sync: comp.", said)
        self.assertIn("REQUIRE_SUBSCRIPTION is off", said)

    def test_check_with_a_password_only_signs_in(self):
        server = FakeServer(account=ID, source="comp", charging=True)
        said = run(server, mode="check")
        self.assertEqual(server.writes, [])
        self.assertNotIn("admin", [token for _, _, token in server.calls])
        self.assertNotIn("REQUIRE_SUBSCRIPTION", said)

    def test_no_takt_sync_is_a_failure_and_still_signs_out(self):
        server = FakeServer(account=ID, entitled=False)
        with self.assertRaises(review.Failed):
            run(server, mode="check")
        self.assertEqual(server.calls[-1][1], "auth/logout?scope=local")

    def test_refuses_a_missing_account_a_bad_address_and_a_short_password(self):
        for kwargs in ({"mode": "check"}, {"email": "x' OR '1'='1"}, {"password": "short"}):
            server = FakeServer()
            with self.assertRaises(review.Failed, msg=kwargs):
                run(server, **kwargs)
            self.assertEqual(server.calls, [])

    def test_the_service_token_is_a_signed_minute(self):
        head, claims, signature = review.service_token("k", 1000).split(".")
        decode = lambda part: base64.urlsafe_b64decode(part + "==")
        self.assertEqual(json.loads(decode(claims))["exp"], 1060)
        self.assertEqual(decode(signature), hmac.new(b"k", f"{head}.{claims}".encode(), hashlib.sha256).digest())


class Wrapper(unittest.TestCase):
    def test_the_password_goes_on_stdin_not_the_command_line(self):
        with tempfile.TemporaryDirectory() as directory:
            ssh = pathlib.Path(directory, "ssh")
            ssh.write_text('#!/bin/sh\necho "$@" > "$0.args"\ncat > "$0.stdin"\n')
            ssh.chmod(0o755)
            env = {**os.environ, "PATH": f"{directory}:{os.environ['PATH']}",
                   "TAKT_HOST": "someone@server", "REVIEW_PASSWORD": "it's \"quoted\" $here"}
            done = subprocess.run(["bash", str(HERE / "review_account.sh")], env=env,
                                  capture_output=True, text=True, check=True)
            self.assertEqual(pathlib.Path(f"{ssh}.args").read_text().strip(), "someone@server python3 -")
            program = pathlib.Path(f"{ssh}.stdin").read_text()
            compile(program, "stdin", "exec")
            settings = {}
            exec(program.splitlines()[0].replace("import os; os.environ.update", "settings.update"),
                 {"settings": settings})
            self.assertEqual(settings["REVIEW_PASSWORD"], env["REVIEW_PASSWORD"])
            self.assertIn(env["REVIEW_PASSWORD"], done.stdout)


if __name__ == "__main__":
    unittest.main()
