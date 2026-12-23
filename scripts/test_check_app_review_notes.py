"""python3 -I -m unittest discover -s scripts -p 'test_check_app_review_notes.py'"""
import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_app_review_notes as check  # noqa: E402

SWIFT = ['Label("Sync", systemImage: "x")', 'Button("Delete account…") {}', 'Label("Subscribe — \\(price) a year")']


def notes(body='Open "Sync".'):
    parts = [f"{i}. {name}\n{body}\n" for i, name in enumerate(check.SECTIONS, 1)]
    return "\n".join(parts)


class CheckAppReviewNotes(unittest.TestCase):
    def test_good_notes_pass(self):
        self.assertEqual(check.problems(notes('"Sync" > "Delete account…", "Subscribe".'), SWIFT), [])

    def test_the_real_notes_pass(self):
        self.assertEqual(check.main(), 0)

    def test_a_renamed_label_fails(self):
        found = check.problems(notes('Open "Synchronise".'), SWIFT)
        self.assertTrue(any('"Synchronise"' in p for p in found), found)

    def test_a_label_must_start_the_string(self):
        # "account…" is inside "Delete account…", not a label of its own.
        self.assertTrue(check.problems(notes('Tap "account…".'), SWIFT))

    def test_a_missing_section_fails(self):
        text = notes().replace("5. REGIONS", "5. COUNTRIES")
        self.assertTrue(any("headings" in p for p in check.problems(text, SWIFT)))

    def test_sections_out_of_order_fail(self):
        text = notes().replace("1. SCREEN RECORDING", "1. REGULATION")
        self.assertTrue(check.problems(text, SWIFT))

    def test_a_password_fails(self):
        self.assertTrue(any("password" in p for p in check.problems(notes("Password: hunter22"), SWIFT)))

    def test_too_long_fails(self):
        self.assertTrue(any("4000" in p for p in check.problems(notes("x" * 4000), SWIFT)))

    def test_urls_and_symbols_are_not_labels(self):
        self.assertEqual(check.quoted_labels('See "https://example.com/a b" and tap "+".'), [])


if __name__ == "__main__":
    unittest.main()
