import datetime
import unittest

import triage_issues as t

FORM = "**Clancy** v{v}\n**GPU** {gpu}\n**RAM** 32 GB\n\n```\n{text}\n```\n\nWhat was happening in the game: \n\n> iex (irm ...)"


def issue(number, title, body="", created="2026-12-30T00:00:00Z", labels=()):
    return t.issues_in([{"number": number, "title": title, "body": body, "createdAt": created, "labels": [{"name": l} for l in labels]}])[0]


class Labels(unittest.TestCase):
    def test_a_lost_card(self):
        i = issue(1, "Crash: host GPU failure: a present", FORM.format(v="3.1.8", gpu="AMD Radeon RX 7600 (8 GB)", text="(0x887A0005)"))
        self.assertEqual(t.labels_of(i, (3, 1, 9)), ["crash", "card lost", "amd", "8 GB", "older version", "needs logs"])
        self.assertEqual(t.signature(i), "card lost")

    def test_a_crash_with_its_logs(self):
        body = FORM.format(v="3.1.9", gpu="NVIDIA GeForce RTX 5080 (16 GB)", text="") + "https://github.com/user-attachments/files/1/a.zip"
        i = issue(2, "Crash: unhandled exception 0xc0000005 at clancy-game.exe+0x23cf683 (write 0x0)", body)
        self.assertEqual(t.labels_of(i, (3, 1, 9)), ["crash", "nvidia"])
        self.assertEqual(t.signature(i), "clancy-game.exe+0x23cf683")

    def test_logs_may_come_in_a_comment(self):
        raw = {"number": 6, "title": "FPS cai", "body": "", "labels": [], "comments": [{"body": "https://github.com/user-attachments/files/1/a.zip"}]}
        self.assertEqual(t.labels_of(t.issues_in([raw])[0]), ["fps"])

    def test_the_forms_own_words_are_no_subject(self):
        i = issue(3, "Suggestion to add a custom icon", "O jogo fechou, travou / The game closed\n**Placa de vídeo / GPU:** RX 6600 8GB")
        self.assertEqual(t.labels_of(i), ["amd", "8 GB"])

    def test_what_is_slow(self):
        self.assertIn("fps", t.labels_of(issue(4, "Jogo cai para 9fps e nao volta !")))
        self.assertIn("fps", t.labels_of(issue(5, "FPS dropping to 5-7 during certain missions.")))


class Digest(unittest.TestCase):
    def test_groups_and_no_mentions(self):
        now = datetime.datetime(2026, 12, 30, 12, tzinfo=datetime.timezone.utc)
        crash = "Crash: unhandled exception 0xc0000005 at clancy-game.exe+0x23cf683 (write 0x0)"
        text = t.digest([issue(9, crash), issue(7, crash, created="2026-12-20T00:00:00Z"), issue(10, "@everyone [x](https://bad.example) slow")], None, now)
        self.assertIn("clancy-game.exe+0x23cf683: 2 (+1), first / primeira #7", text)
        self.assertNotIn("@", text)
        self.assertNotIn("bad.example", text)


if __name__ == "__main__":
    unittest.main()
