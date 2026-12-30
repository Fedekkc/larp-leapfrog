import datetime
import unittest

import suggestions as s

NOW = datetime.datetime(2026, 12, 30, 12, tzinfo=datetime.timezone.utc)


def number(hours):
    at = NOW - datetime.timedelta(hours=hours)
    return str((int(at.timestamp() * 1000) - 1420070400000) << 22)


def message(hours, text, reactions=(), **more):
    return {"id": number(hours), "type": 0, "content": text, "author": {}, "reactions": [{"count": n} for n in reactions], **more}


class Suggestions(unittest.TestCase):
    def test_answers_bots_and_chatter_are_left_out(self):
        found = s.of_messages([
            message(2, "A colour filter that takes the yellow away"),
            message(2, "I agree with this one very much indeed", message_reference={"message_id": "1"}),
            message(2, "This one was written by some program", author={"bot": True}),
            message(2, "me too"),
        ])
        self.assertEqual([f["text"] for f in found], ["A colour filter that takes the yellow away"])

    def test_no_link_or_mention_gets_through(self):
        text = s.of_messages([message(2, "@everyone please add https://example.com/x to the launcher")])[0]["text"]
        self.assertNotIn("@", text)
        self.assertNotIn("http", text)

    def test_new_ones_and_the_most_voted(self):
        found = s.of_messages([message(2, "Something quite new for the launcher"), message(400, "A forum for the suggestions, please", (10, 1))])
        text = s.digest(found, NOW)
        self.assertIn("1 novas em 24 h", text)
        self.assertIn("- 10: A forum for the suggestions, please", text)

    def test_an_answered_post_is_not_news(self):
        found = s.of_threads([{"id": number(2), "name": "Already in Clancy", "applied_tags": ["7"]}], {"7": "Já existe / Exists"}, lambda _: None)
        self.assertNotIn("Already in Clancy", s.digest(found, NOW))

    def test_a_post_with_an_answer_waits_no_more(self):
        posts = [{"id": number(300), "name": "Play time", "applied_tags": ["7"]}, {"id": number(300), "name": "Rich presence", "applied_tags": []}]
        found = s.of_threads(posts, {"7": "Já existe / Exists"}, lambda _: {"reactions": [{"count": 4}]})
        text = s.digest(found, NOW)
        self.assertNotIn("Play time", text)
        self.assertIn("- 4: Rich presence", text)


if __name__ == "__main__":
    unittest.main()
