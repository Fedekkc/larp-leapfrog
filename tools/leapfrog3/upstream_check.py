#!/usr/bin/env python3
"""larp-leapfrog 3: what a new upstream version does to the fork, before anything is rebased.

    python3 tools/leapfrog3/upstream_check.py --list                 # is there a tag newer than the base?
    python3 tools/leapfrog3/upstream_check.py --fetch v3.1.5         # report for that tag
    python3 tools/leapfrog3/upstream_check.py --backtest v3.1.3      # the same question for the last version (how often it hits us)

The base is the upstream tag VERSION names (`3.1.4-leapfrog3.1` -> `v3.1.4`), the fork is HEAD; `--base` and `--fork` say otherwise.

Only reads: no branch, no worktree, no file of the repository changes (the trial merge is `git merge-tree`, in memory; `--fetch`
adds the upstream's objects and tags). Standard library only. `docs/LEAPFROG3-UPSTREAM.md` says how to read the report.

The files "where we have hooks" are not written anywhere: they are the files of `base..fork` that upstream has too (status M, D, R).
"""
import argparse
import os
import re
import subprocess
import sys

UPSTREAM = "https://github.com/ka1qux/clancy-larp"
HERE = os.path.dirname(os.path.abspath(__file__))
# Lines of ours and of theirs this near to one another count as a likely conflict (git needs untouched lines between two changes).
NEAR = 3
# Words in a commit's title or body that make it worth reading for a 8 GB AMD card, whatever files it touches.
WORDS = (
    r"8 ?GB|small cards?|AMD|Radeon|RDNA|RX ?\d{4}|memory|budget|heap|resident|residency|evict|reclaim|moved out|outside the card|beside|"
    r"VRAM|ray|BLAS|TLAS|XeSS|FSR|DLSS|frame generation|sharpen|crash|hang|lost card|device removed|TDR|stream"
)


def git(*args, check=True, cwd=None):
    done = subprocess.run(["git", *args], cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace")
    if check and done.returncode != 0:
        sys.exit(f"git {' '.join(args)}: {done.stderr.strip()}")
    return done.stdout if check else (done.returncode, done.stdout, done.stderr)


def based(path=os.path.join(HERE, "..", "..", "VERSION")):
    """`3.1.4-leapfrog3.1` in VERSION -> `v3.1.4`: the upstream tag this tree stands on."""
    try:
        with open(path, encoding="utf-8") as f:
            return "v" + f.readline().strip().split("-")[0]
    except OSError:
        return None


def version(tag):
    """`v3.1.10` -> (3, 1, 10); None for what is not a plain version (tests, dates)."""
    m = re.fullmatch(r"v(\d{1,3})\.(\d+)\.(\d+)", tag)
    return tuple(map(int, m.groups())) if m else None


def newer(tags, base):
    """The plain versions of `tags` above `base`, oldest first."""
    at = version(base)
    return sorted((t for t in set(tags) if version(t) and at and version(t) > at), key=version)


def hunks(text):
    """`git diff -U0` -> {path: [(old_first, old_last, new_first, new_last)]}. A pure insertion after line n is (n, n+1) on the side it is not on."""
    out, path = {}, None
    for line in text.splitlines():
        if line.startswith("+++ "):
            path = None if line[4:] == "/dev/null" else line[6:]
        elif line.startswith("--- ") and line[4:] != "/dev/null" and path is None:
            path = line[6:]
        elif line.startswith("@@") and path:
            m = re.match(r"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", line)
            a, an, b, bn = int(m[1]), int(m[2] or 1), int(m[3]), int(m[4] or 1)
            out.setdefault(path, []).append((a, a + an - 1 if an else a + 1, b, b + bn - 1 if bn else b + 1))
    return out


def clashes(ours, theirs, near=NEAR):
    """Pairs of ranges (first, last) that overlap or lie within `near` lines."""
    return [(o, t) for o in ours for t in theirs if o[0] - near <= t[1] and t[0] - near <= o[1]]


def hooks(base, fork):
    """(files of upstream that the fork changes, files the fork adds)."""
    changed, added = [], []
    for line in git("diff", "--name-status", "-M", f"{base}..{fork}").splitlines():
        status, *paths = line.split("\t")
        (added if status == "A" else changed).append(paths[0])
    return changed, added


def commits(a, b):
    out = []
    for block in git("log", "--reverse", "--format=%x1e%h%x1f%ad%x1f%s%x1f%b%x1f", "--date=short", "--name-only", f"{a}..{b}").split("\x1e")[1:]:
        sha, date, title, body, files = block.split("\x1f")
        out.append({"sha": sha, "date": date, "title": title, "body": body.strip(), "files": [f for f in files.splitlines() if f]})
    return out


def uses(base, fork, added):
    """What of upstream's the fork's own lines call by path (`super::strayed::bytes`): {(file, name)}. Found, not listed by hand."""
    found = set()
    diff = git("diff", "-U0", f"{base}..{fork}", "--", "*.rs")
    path = None
    for line in diff.splitlines():
        if line.startswith("+++ b/"):
            path = line[6:]
        elif line.startswith("+") and not line.startswith("+++") and path:
            for module, name in re.findall(r"\b(?:super|self|crate::render|crate::system)::(\w+)::(\w+)", line):
                if module.startswith("fork_"):
                    continue
                folder = os.path.dirname(path)
                for folder in ([folder] if "super::" in line or "self::" in line else []) + [re.sub(r"/src/.*", "/src/render", path), re.sub(r"/src/.*", "/src/system", path)]:
                    for file in (f"{folder}/{module}.rs", f"{folder}/{module}/mod.rs"):
                        if file not in added and git("cat-file", "-e", f"{base}:{file}", check=False)[0] == 0:
                            found.add((file, name))
                            break
                    else:
                        continue
                    break
    return sorted(found)


def defined(rev, file, name):
    """The lines of `file` at `rev` that define `name`, without their indent; None if the file is gone."""
    code, text, _ = git("show", f"{rev}:{file}", check=False)
    if code != 0:
        return None
    is_it = re.compile(rf"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+|unsafe\s+|extern\s+\"[^\"]*\"\s+)*(?:fn|const|static|struct|enum|type|trait|mod)\s+{re.escape(name)}\b")
    return [line.strip() for line in text.splitlines() if is_it.match(line)]


def watched(path=os.path.join(HERE, "upstream_watch.tsv")):
    """The numbers of upstream the fork and its simulator rest on: (file, name, why)."""
    rows = []
    if os.path.exists(path):
        with open(path, encoding="utf-8") as f:
            for line in f:
                if line.strip() and not line.startswith("#"):
                    rows.append(tuple(part.strip() for part in line.rstrip("\n").split("\t", 2)))
    return rows


def trial(fork, tag):
    """The files a merge of `tag` into `fork` leaves in conflict (None if this git cannot say)."""
    code, out, _ = git("merge-tree", "--write-tree", "--name-only", "--no-messages", fork, tag, check=False)
    if code not in (0, 1):
        return None
    return [line for line in out.splitlines()[1:] if line]


def report(base, fork, tag, back=None):
    """The report as lines of Markdown, and how many likely conflicts it found."""
    changed, added = hooks(base, fork)
    # Forward: what upstream did from our base to `tag`, in the base's line numbers. Backtest: what it did from `back` to our base,
    # in the base's numbers too (the new side), against the lines our hooks sit on now.
    a, b, side = (back, base, 2) if back else (base, tag, 0)
    log = commits(a, b)
    theirs = hunks(git("diff", "-U0", f"{a}..{b}", "--", *changed)) if changed else {}
    ours = hunks(git("diff", "-U0", f"{base}..{fork}", "--", *changed)) if changed else {}
    out = [f"# upstream {a}..{b} against the fork ({base}..{fork})" + (" — BACKTEST" if back else ""), ""]
    out += [f"- commits of upstream: {len(log)}; files with hooks of ours: {len(changed)}; files of ours alone: {len(added)}"]
    touching = [c for c in log if set(c["files"]) & set(changed)]
    out += [f"- commits that touch a file with hooks: {len(touching)}", ""]

    out += ["## 1. Files with hooks that upstream changed", "", "| file | commits | hunks theirs/ours | verdict |", "|---|---|---|---|"]
    likely = []
    for file in changed:
        if file not in theirs:
            continue
        mine = [(h[0], h[1]) for h in ours.get(file, [])]
        its = [(h[side], h[side + 1]) for h in theirs[file]]
        hit = clashes(mine, its)
        if hit:
            likely.append(file)
        shas = " ".join(c["sha"] for c in log if file in c["files"])
        where = "; ".join(f"ours {o[0]}-{o[1]} / theirs {t[0]}-{t[1]}" for o, t in hit[:4]) + (" …" if len(hit) > 4 else "")
        out.append(f"| `{file}` | {shas} | {len(its)}/{len(mine)} | " + (f"**LIKELY CONFLICT** ({where})" if hit else "same file, other lines: should merge by itself") + " |")
    if len(out) and out[-1].startswith("|---"):
        out.append("| (none) | | | |")
    collide = [f for f in added if not back and git("cat-file", "-e", f"{tag}:{f}", check=False)[0] == 0]
    if collide:
        out += ["", "**Upstream now has files with the names of ours** (add/add): " + ", ".join(f"`{f}`" for f in collide)]
        likely += collide

    if not back:
        real = trial(fork, tag)
        out += ["", "## 2. Trial merge (`git merge-tree`, nothing written)", ""]
        if real is None:
            out.append("- this git has no `merge-tree --write-tree` (needs 2.38): not tried")
        elif real:
            out += [f"- **{len(real)} file(s) in conflict:**"] + [f"  - `{f}`" for f in real]
        else:
            out.append("- merges without conflicts (which says nothing of whether it builds: see section 3)")
        likely = sorted(set(likely) | set(real or []))

    out += ["", "## 3. What our code calls of upstream's, and the numbers it rests on", "", "| where | name | before | after | |", "|---|---|---|---|---|"]
    moved = 0
    rows = watched()
    rows += [(file, name, "called by the fork") for file, name in uses(base, fork, added) if (file, name) not in {r[:2] for r in rows}]
    for file, name, why in rows:
        before, after = defined(a, file, name), defined(b, file, name)
        if before == after:
            continue
        moved += 1
        show = lambda d: "file gone" if d is None else ("gone" if not d else "<br>".join(f"`{x[:110]}`" for x in d))
        out.append(f"| `{os.path.basename(file)}` | `{name}` | {show(before)} | {show(after)} | {why} |")
    if not moved:
        out.append(f"| (none of the {len(rows)} changed) | | | | |")

    out += ["", "## 4. Commits to read", ""]
    word = re.compile(WORDS, re.I)
    for c in log:
        mine = sorted(set(c["files"]) & set(changed))
        said = sorted({m.group(0).lower() for m in word.finditer(c["title"] + "\n" + c["body"])})
        if not mine and not said:
            continue
        out.append(f"- `{c['sha']}` {c['date']} **{c['title']}**")
        if mine:
            out.append("  - touches hooks: " + ", ".join(f"`{os.path.basename(f)}`" for f in mine))
        if said:
            out.append("  - words: " + ", ".join(said[:12]))
        for line in c["body"].splitlines()[:6]:
            if line.strip():
                out.append(f"  > {line.strip()[:200]}")
    quiet = [c for c in log if not (set(c["files"]) & set(changed)) and not word.search(c["title"] + "\n" + c["body"])]
    out += ["", f"({len(quiet)} other commits: " + "; ".join(c["title"][:60] for c in quiet[:20]) + (" …" if len(quiet) > 20 else "") + ")"]

    out += ["", "## Summary", ""]
    if back:
        out.append(f"- BACKTEST: of {len(changed)} files with hooks, {len([f for f in changed if f in theirs])} were changed by {a}..{b} and {len(likely)} on the very lines our hooks sit on now.")
    elif not log:
        out.append(f"- `{tag}` has nothing that `{base}` lacks: nothing to do.")
    else:
        out.append(f"- likely conflicts: {len(likely)}" + (": " + ", ".join(f"`{os.path.basename(f)}`" for f in likely) if likely else " (a plain rebase should do)"))
        out.append(f"- names or numbers of upstream that changed under the fork: {moved}" + (" — read section 3 before trusting the simulator's tables" if moved else ""))
    return out, len(likely), moved


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    p.add_argument("tag", nargs="?", help="the upstream tag (or any revision) to look at")
    p.add_argument("--base", default=based(), help="the upstream tag the fork stands on (default: what VERSION names, %(default)s)")
    p.add_argument("--fork", default="HEAD", help="the fork's branch (default: %(default)s)")
    p.add_argument("--remote", default=UPSTREAM, help="upstream's repository (default: %(default)s)")
    p.add_argument("--list", action="store_true", help="only say which versions upstream has above --base (asks the remote)")
    p.add_argument("--fetch", action="store_true", help="fetch upstream's tags first")
    p.add_argument("--backtest", metavar="OLDER", help="look at OLDER..base instead: what the last version would have hit")
    p.add_argument("--out", help="write the report here as well")
    args = p.parse_args(argv)

    if not args.base:
        p.error("no VERSION here: --base")
    if args.fetch:
        git("fetch", "--quiet", "--tags", args.remote)
    if args.list:
        tags = [line.split("refs/tags/")[1].replace("^{}", "") for line in git("ls-remote", "--tags", args.remote).splitlines() if "refs/tags/" in line]
        new = newer(tags, args.base)
        print(f"upstream versions above {args.base}: " + (", ".join(new) if new else "none"))
        return 0 if not new else 10
    if not args.tag and not args.backtest:
        p.error("a tag, --list or --backtest")
    for rev in filter(None, [args.base, args.fork, args.tag, args.backtest]):
        if git("rev-parse", "--verify", "--quiet", f"{rev}^{{commit}}", check=False)[0] != 0:
            sys.exit(f"{rev}: not in this repository (try --fetch)")
    lines, likely, moved = report(args.base, args.fork, args.tag, args.backtest)
    text = "\n".join(lines) + "\n"
    sys.stdout.write(text)
    if args.out:
        with open(args.out, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
    # 0: nothing in the way; 1: something to resolve or re-check by hand.
    return 1 if (likely or moved) and not args.backtest else 0


if __name__ == "__main__":
    sys.exit(main())
