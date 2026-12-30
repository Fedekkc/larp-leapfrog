#!/usr/bin/env python3
"""A daily digest of the suggestions made in Discord: the new ones, and the most voted that wait for an answer.

    suggestions.py --channel ID [--discord]
    suggestions.py --from FILE            the same from saved messages (JSON), without the network

Reads with the bot of DISCORD_BOT_TOKEN, which needs to see that one channel and its history and nothing else. The channel may be a text channel or a
forum. It answers nobody and changes nothing; with --discord the digest goes to DISCORD_ISSUES_WEBHOOK. What people write is data: it is cut short,
stripped of links and mentions and shown without the writer's name.
"""
import argparse
import datetime
import json
import os
import re
import sys
import urllib.error
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from triage_issues import plain, post

API = "https://discord.com/api/v10"
FORUM = 15
DAYS = 60
# The marks that say a suggestion has had its answer: a forum's tags.
ANSWERED = ("feito", "done", "já existe", "exists", "recusado", "declined", "planejado", "planned")


def ask(path, token):
    request = urllib.request.Request(API + path, headers={"Authorization": "Bot " + token, "User-Agent": "DiscordBot (clancy-suggestions, 1)"})
    with urllib.request.urlopen(request, timeout=30) as answer:
        return json.load(answer)


def votes(message):
    """The most anyone could have agreed: one person's three reactions count once."""
    return max((r["count"] for r in message.get("reactions") or []), default=0)


def when(snowflake):
    return datetime.datetime.fromtimestamp(((int(snowflake) >> 22) + 1420070400000) / 1000, datetime.timezone.utc)


def of_messages(messages):
    """One suggestion a message, without answers to others, the program's own notes and what is too short to be an idea."""
    out = []
    for m in messages:
        text = plain(" ".join((m.get("content") or "").split()))
        if m.get("type", 0) != 0 or (m.get("author") or {}).get("bot") or m.get("message_reference") or len(text) < 25:
            continue
        out.append({"id": m["id"], "text": text, "votes": votes(m), "answered": False})
    return out


def of_threads(threads, tags, first):
    """One suggestion a post: its title, its first message's votes and its tags."""
    out = []
    for t in threads:
        names = [tags.get(i, "").lower() for i in t.get("applied_tags") or []]
        out.append({"id": t["id"], "text": plain(t["name"]), "votes": votes(first(t["id"]) or {}),
                    "answered": any(a in name for name in names for a in ANSWERED)})
    return out


def read(channel, token, now):
    about = ask(f"/channels/{channel}", token)
    since = now - datetime.timedelta(days=DAYS)
    if about["type"] != FORUM:
        messages, before = [], ""
        while True:
            page = ask(f"/channels/{channel}/messages?limit=100{before}", token)
            messages += [m for m in page if when(m["id"]) > since]
            if len(page) < 100 or when(page[-1]["id"]) <= since:
                return of_messages(messages)
            before = f"&before={page[-1]['id']}"

    def first(thread):
        try:
            return ask(f"/channels/{thread}/messages/{thread}", token)
        except urllib.error.HTTPError as e:
            if e.code == 404:
                return None
            raise
    threads = [t for t in ask(f"/guilds/{about['guild_id']}/threads/active", token)["threads"] if t["parent_id"] == channel]
    threads += ask(f"/channels/{channel}/threads/archived/public?limit=100", token)["threads"]
    return of_threads([t for t in threads if when(t["id"]) > since], {t["id"]: t["name"] for t in about.get("available_tags") or []}, first)


def digest(suggestions, now):
    new = [s for s in suggestions if not s["answered"] and now - when(s["id"]) < datetime.timedelta(days=1)]
    waiting = sorted((s for s in suggestions if not s["answered"] and s["votes"] > 1), key=lambda s: -s["votes"])[:8]
    lines = [f"**Sugestões / Suggestions: {len(new)} novas em 24 h / new in 24 h**"] + [f"- {s['text']}" for s in new[:10]]
    if waiting:
        lines += ["", f"**Mais votadas em {DAYS} dias / Most voted in {DAYS} days**"] + [f"- {s['votes']}: {s['text']}" for s in waiting]
    return "\n".join(lines)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--channel", default="")
    p.add_argument("--from", dest="file")
    p.add_argument("--discord", action="store_true")
    a = p.parse_args()
    now = datetime.datetime.now(datetime.timezone.utc)
    token = os.environ.get("DISCORD_BOT_TOKEN")
    if a.file:
        with open(a.file, encoding="utf-8") as f:
            found = of_messages(json.load(f))
    elif not token:
        print("::warning::DISCORD_BOT_TOKEN is not set: no digest of the suggestions", file=sys.stderr)
        return
    elif not re.fullmatch(r"\d{15,21}", a.channel):
        p.error("--channel needs a channel's number")
    else:
        found = read(a.channel, token, now)
    text = digest(found, now)
    print(text)
    url = os.environ.get("DISCORD_ISSUES_WEBHOOK")
    if a.discord and url and found:
        post(text, url)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
