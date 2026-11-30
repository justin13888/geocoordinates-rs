"""Gate the full-tree mutation run against `mutants-baseline.txt`.

cargo-mutants writes each surviving mutant to `mutants.out/missed.txt` and each
timed-out one to `mutants.out/timeout.txt`, one per line, as
`FILE:LINE:COLUMN: DESCRIPTION`. The line and column move with every unrelated
edit above the mutant, so this gate drops them: a mutant's stable identifier is
its outcome, file and description, written `missed FILE: DESCRIPTION` (or
`timeout ...`). The same identifier can name two mutants (one function holding
the same expression twice), so both lists are compared as multisets.

Subcommands:

- `compare --shards N BASELINE ROOT` merges the lists of the N shards'
  `mutants.out` directories under ROOT (one subdirectory each, as the weekly
  workflow downloads them; fewer, or one whose `outcomes.json` has no
  `end_time`, means a shard did not finish and fails the gate), and fails
  when a mutant is missed or timed out but not on the baseline (a new gap),
  or is on the baseline but no longer missed or timed out (a stale entry:
  delete it, so the list keeps naming only real gaps). With `--summary FILE`
  it appends a Markdown report to FILE.
- `ratchet BASELINE BASE_REF` fails when BASELINE holds an entry, or one more
  copy of an entry, than BASELINE at git ref BASE_REF: the list may only shrink.
  A base without the file, or an unresolved ref outside CI, passes with a note.
"""

import argparse
import collections
import json
import os
import pathlib
import re
import subprocess
import sys

OUTCOMES = ("missed", "timeout")
LINE = re.compile(r"^(?P<file>[^:\s][^:]*):[0-9]+:[0-9]+: (?P<desc>.+)$")


def stable_id(outcome, line):
    """The identifier of one `mutants.out` list line, or None for a blank line."""
    line = line.strip()
    if not line:
        return None
    match = LINE.match(line)
    if match is None:
        raise ValueError(f"unrecognized cargo-mutants line: {line!r}")
    return f"{outcome} {match['file']}: {match['desc']}"


def read_out_dirs(root, shards):
    """Every missed and timed-out mutant the `mutants.out` dirs under root record."""
    out_dirs = sorted(d for d in pathlib.Path(root).iterdir() if d.is_dir())
    if len(out_dirs) != shards:
        raise ValueError(f"{root}: {len(out_dirs)} shard directories, expected {shards}")
    found = collections.Counter()
    for out_dir in out_dirs:
        # cargo-mutants rewrites outcomes.json as it goes and sets `end_time`
        # only once every mutant is tested, so a shard stopped at its time
        # limit leaves the file without one.
        outcomes = out_dir / "outcomes.json"
        if not outcomes.is_file() or json.loads(outcomes.read_text())["end_time"] is None:
            raise ValueError(f"{out_dir}: the shard did not finish (no end_time in outcomes.json)")
        for outcome in OUTCOMES:
            path = out_dir / f"{outcome}.txt"
            if path.is_file():
                for line in path.read_text(encoding="utf-8").splitlines():
                    ident = stable_id(outcome, line)
                    if ident is not None:
                        found[ident] += 1
    return found


def parse_baseline(text, name):
    """The entries of a baseline file: one identifier per line, `#` comments."""
    entries = collections.Counter()
    for number, line in enumerate(text.splitlines(), start=1):
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        outcome, _, rest = line.partition(" ")
        if outcome not in OUTCOMES or not re.match(r"^[^:\s][^:]*: .+$", rest):
            raise ValueError(
                f"{name}:{number}: expected `missed FILE: DESCRIPTION` or "
                f"`timeout FILE: DESCRIPTION`, got {line!r}"
            )
        entries[line] += 1
    return entries


def expand(counter):
    return sorted(counter.elements())


def compare(args):
    baseline_path = pathlib.Path(args.baseline)
    baseline = parse_baseline(baseline_path.read_text(encoding="utf-8"), args.baseline)
    found = read_out_dirs(args.root, args.shards)
    new = expand(found - baseline)
    stale = expand(baseline - found)
    if args.summary:
        with open(args.summary, "a", encoding="utf-8") as summary:
            summary.write("## Mutation baseline\n\n")
            summary.write(f"{sum(found.values())} missed or timed out, ")
            summary.write(f"{sum(baseline.values())} on the baseline.\n\n")
            for title, items in (("Not on the baseline", new), ("Stale baseline entries", stale)):
                if items:
                    summary.write(f"### {title}\n\n```\n" + "\n".join(items) + "\n```\n\n")
    for item in new:
        print(f"mutants-baseline: new: {item}", file=sys.stderr)
    for item in stale:
        print(f"mutants-baseline: stale: {item}", file=sys.stderr)
    if new or stale:
        print(
            f"mutants-baseline: {len(new)} new, {len(stale)} stale vs {args.baseline}; "
            "kill a new mutant with a test (or argue it equivalent in "
            ".cargo/mutants.toml), and delete a stale entry",
            file=sys.stderr,
        )
        return 1
    print(f"mutants-baseline: all {sum(found.values())} surviving mutants are on {args.baseline}")
    return 0


def ratchet(args):
    path = pathlib.Path(args.baseline)
    if not path.is_file():
        print(f"mutants-baseline: {args.baseline} is missing", file=sys.stderr)
        return 1
    current = parse_baseline(path.read_text(encoding="utf-8"), args.baseline)
    resolved = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", f"{args.base}^{{commit}}"],
        stdout=subprocess.DEVNULL,
    )
    if resolved.returncode != 0:
        if os.environ.get("CI") == "true":
            print(f"mutants-baseline: no '{args.base}' ref under CI", file=sys.stderr)
            return 1
        print(f"mutants-baseline: warning: no '{args.base}' ref; skipping the comparison.")
        return 0
    shown = subprocess.run(
        ["git", "show", f"{args.base}:{args.baseline}"],
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )
    if shown.returncode != 0:
        print(f"mutants-baseline: {args.base} has no {args.baseline}; skipping the comparison.")
        return 0
    base = parse_baseline(shown.stdout, f"{args.base}:{args.baseline}")
    added = expand(current - base)
    for item in added:
        print(f"mutants-baseline: added: {item}", file=sys.stderr)
    if added:
        print(
            f"mutants-baseline: {len(added)} entries added vs {args.base}; "
            "the baseline may only shrink",
            file=sys.stderr,
        )
        return 1
    print(f"mutants-baseline: {sum(current.values())} entries, none added vs {args.base}.")
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("compare")
    p.add_argument("--summary")
    p.add_argument("--shards", type=int, required=True)
    p.add_argument("baseline")
    p.add_argument("root")
    p.set_defaults(func=compare)
    p = sub.add_parser("ratchet")
    p.add_argument("baseline")
    p.add_argument("base")
    p.set_defaults(func=ratchet)
    args = parser.parse_args(argv)
    try:
        return args.func(args)
    except ValueError as error:
        print(f"mutants-baseline: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
