#!/usr/bin/env python3
"""Sorts the public issues: labels for each one, and a daily digest of all that are open.

    triage_issues.py label  < event or list of issues (JSON)     what labels each one gets
    triage_issues.py digest < list of issues (JSON)              the digest, as Markdown
    --apply (label): adds them through `gh`; without it they are only printed
    --discord (digest): also posts it to DISCORD_ISSUES_WEBHOOK, if that is set
    --latest X.Y.Z: the last release, to tell which reports are of an older one

It adds labels, and takes "needs logs" away once a zip is there: it writes no comment and closes nothing. What an issue says is data: it is matched against the patterns below and never run
nor passed to a shell.
"""
import argparse
import collections
import datetime
import json
import os
import re
import subprocess
import sys
import urllib.request

LABELS = {
    "crash": ("d73a4a", "The game closed by itself"),
    "card lost": ("b60205", "The graphics card stopped (device removed or hung)"),
    "fps": ("fbca04", "Slow, or slower after a while"),
    "picture": ("c5def5", "Something looks wrong"),
    "sound": ("c5def5", "Something sounds wrong"),
    "controls": ("c5def5", "Keyboard, mouse, controller"),
    "amd": ("ededed", "Radeon card"),
    "nvidia": ("ededed", "GeForce card"),
    "intel": ("ededed", "Arc card"),
    "8 GB": ("ededed", "Card with 8 GB or less"),
    "linux": ("ededed", "Under Proton or Wine"),
    "older version": ("cccccc", "Reported with a version before the last release"),
    "needs logs": ("e99695", "No logs zip attached"),
}

LOST = re.compile(r"device removed|device_removed|device_hung|0x887a000[567]|device is gone|comes back from the card|host gpu failure", re.I)
CRASH = re.compile(r"\bcrash|unhandled exception|out of memory:|fecha(?:ndo|mento)? (?:sozinho|ao)|\bjogo cai ao\b", re.I)
FPS = re.compile(r"fps\b|\bvram\b|desempenho|perform[ao]n?ce|câmera lenta|slow motion|stutter|travad", re.I)
PICTURE = re.compile(r"textur|tattoo|tatuag|flicker|pisca|artifact|artefato|ghost|raios de luz|light rays|resolution always", re.I)
SOUND = re.compile(r"\baudio|áudio|\bsound|\bsom\b|crackl", re.I)
CONTROLS = re.compile(r"mouse|keyboard|teclado|controller|controle|gatilho|\bkey\b|button prompt", re.I)
ATTACHED = re.compile(r"https://github\.com/(?:user-attachments/files/|[\w.-]+/[\w.-]+/files/)", re.I)
CODE = re.compile(r"(?:unhandled exception 0x[0-9a-f]+ at )([\w.\- ]+?\+0x[0-9a-f]+)", re.I)


def field(body, name):
    """What stands behind a bold name of the report form: `**GPU** ...`, or `**Placa / GPU:** ...`."""
    m = re.search(r"\*\*[^*\n]*" + name + r"[^*\n]*\*\*[ \t]*([^\n]*)", body, re.I)
    return m.group(1).strip() if m else ""


def version_of(issue):
    said = re.search(r"\d+\.\d+\.\d+", field(issue["body"], "Clancy"))
    return tuple(map(int, said.group().split("."))) if said else None


def signature(issue):
    """What makes two crashes the same one, or nothing."""
    text = issue["title"] + "\n" + issue["body"]
    m = CODE.search(text)
    if m:
        # (An image's own name has a number that differs between builds of the title's program.)
        return re.sub(r"clancy-image-[0-9a-f]+\.dll", "image", m.group(1))
    return "card lost" if LOST.search(text) else None


def labels_of(issue, latest=None):
    title, body = issue["title"], issue["body"]
    # (The form's own text speaks of crashes and commands: only the title and the filled-in lines count for the subject.)
    crash = bool(CRASH.search(title)) or bool(CODE.search(body))
    lost = bool(LOST.search(title)) or (crash and bool(LOST.search(body)))
    got = []
    if crash:
        got.append("crash")
    if lost:
        got.append("card lost")
    if not crash:
        got += [name for name, of in (("fps", FPS), ("picture", PICTURE), ("sound", SOUND), ("controls", CONTROLS)) if of.search(title)]
    card = field(body, "GPU") or title
    for name, of in (("amd", r"radeon|\brx ?\d{4}"), ("nvidia", r"geforce|\brtx|\bgtx"), ("intel", r"\barc\b")):
        if re.search(of, card, re.I):
            got.append(name)
            break
    size = re.search(r"\(?\b(\d+(?:[.,]\d+)?) ?GB", card, re.I)
    if size and float(size.group(1).replace(",", ".")) <= 8.5:
        got.append("8 GB")
    if re.search(r"linux|proton|cachyos|steam ?deck", title + field(body, "Windows") + field(body, "OS"), re.I):
        got.append("linux")
    version = version_of(issue)
    if latest and version and version < latest:
        got.append("older version")
    if (crash or "fps" in got) and not ATTACHED.search(body + "\n".join(issue["comments"])):
        got.append("needs logs")
    return got


def issues_in(data):
    if isinstance(data, dict):
        data = [data["issue"]] if "issue" in data else [data]
    return [{**i, "title": i.get("title") or "", "body": i.get("body") or "", "labels": [l["name"] for l in i.get("labels") or []],
             "comments": [c.get("body") or "" for c in (i["comments"] if isinstance(i.get("comments"), list) else [])],
             "created": i.get("createdAt") or i.get("created_at") or ""} for i in data]


def gh(*args):
    subprocess.run(["gh", *args], check=True, stdout=subprocess.DEVNULL)


def label(issues, latest, apply, repo):
    if apply:
        for name, (colour, about) in LABELS.items():
            gh("label", "create", name, "-R", repo, "--color", colour, "--description", about, "--force")
    for issue in issues:
        right = labels_of(issue, latest)
        new = [name for name in right if name not in issue["labels"]]
        gone = [name for name in ("needs logs",) if name in issue["labels"] and name not in right]
        print(f"#{int(issue['number'])}: {', '.join(new + ['no more ' + name for name in gone]) or 'nothing new'}")
        if apply and new + gone:
            changes = [a for name in new for a in ("--add-label", name)] + [a for name in gone for a in ("--remove-label", name)]
            gh("issue", "edit", str(int(issue["number"])), "-R", repo, *changes)


def plain(text):
    """A title as it can stand in Markdown and in Discord: no mention, no link, no markup."""
    return re.sub(r"[`*_~|<>\[\]@\\]|https?://\S+", "", text).strip()[:90]


def digest(issues, latest, now=None):
    now = now or datetime.datetime.now(datetime.timezone.utc)
    age = lambda i: now - datetime.datetime.fromisoformat(i["created"].replace("Z", "+00:00"))
    new = [i for i in issues if age(i) < datetime.timedelta(days=1)]
    groups = collections.defaultdict(list)
    for i in issues:
        if signature(i):
            groups[signature(i)].append(i)
    count = lambda name, of: sum(name in labels_of(i, latest) for i in of)
    lines = [f"**{len(issues)} open / abertas, {len(new)} new in 24 h / novas em 24 h**"]
    lines.append(", ".join(f"{name}: {count(name, issues)} (+{count(name, new)})" for name in ("card lost", "crash", "fps", "picture", "8 GB")))
    lines += ["", "**Same crash / Mesma queda**"]
    for name, of in sorted(groups.items(), key=lambda g: -len(g[1])):
        if len(of) > 1:
            first = min(int(i["number"]) for i in of)
            lines.append(f"- {plain(name)}: {len(of)} (+{sum(i in new for i in of)}), first / primeira #{first}")
    others = [i for i in new if not signature(i)]
    if others:
        lines += ["", "**New, not a crash / Novas, sem queda**"] + [f"- #{int(i['number'])} {plain(i['title'])}" for i in others[:15]]
    versions = collections.Counter(".".join(map(str, version_of(i))) if version_of(i) else "?" for i in new)
    if versions:
        lines += ["", "**Versions / Versões (24 h):** " + ", ".join(f"{v}: {n}" for v, n in versions.most_common(6))]
    return "\n".join(lines)


def post(text, url):
    body = json.dumps({"content": text[:1990], "allowed_mentions": {"parse": []}}).encode()
    request = urllib.request.Request(url, body, {"Content-Type": "application/json", "User-Agent": "clancy-triage"})
    with urllib.request.urlopen(request, timeout=30) as answer:
        print(f"Discord: {answer.status}", file=sys.stderr)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("what", choices=["label", "digest"])
    p.add_argument("--apply", action="store_true")
    p.add_argument("--discord", action="store_true")
    p.add_argument("--latest", default="")
    p.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", ""))
    a = p.parse_args()
    m = re.search(r"\d+\.\d+\.\d+", a.latest)
    latest = tuple(map(int, m.group().split("."))) if m else None
    issues = issues_in(json.loads(sys.stdin.buffer.read().decode("utf-8")))
    if a.what == "label":
        if a.apply and not a.repo:
            p.error("--apply needs --repo")
        return label(issues, latest, a.apply, a.repo)
    text = digest(issues, latest)
    print(text)
    url = os.environ.get("DISCORD_ISSUES_WEBHOOK")
    if a.discord and url:
        post(text, url)
    elif a.discord:
        print("::warning::DISCORD_ISSUES_WEBHOOK is not set: the digest is only in this run's summary", file=sys.stderr)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    main()
