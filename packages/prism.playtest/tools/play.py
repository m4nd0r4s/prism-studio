#!/usr/bin/env python3
"""Sends commands to a game that runs with PRISM_PLAYTEST=<dir>, and prints its answers.

    play.py <dir> "hold W 3" "look 200 0" "shot now"      (or one command per line on the standard input)
"""
import os, sys, time

d = sys.argv[1]
todo = [c for a in (sys.argv[2:] or sys.stdin.read().splitlines()) for c in a.split(";") if c.strip()]
out = os.path.join(d, "out")
seen = os.path.getsize(out) if os.path.exists(out) else 0
with open(os.path.join(d, "in"), "a") as f:
    f.write("".join(c.strip() + "\n" for c in todo))
left, end, buf = len(todo), time.time() + float(os.environ.get("TIMEOUT", "300")), ""
while left > 0 and time.time() < end:
    time.sleep(0.05)
    if not os.path.exists(out):
        continue
    with open(out) as f:
        f.seek(seen)
        text = f.read()
        seen = f.tell()
    buf += text
    *lines, buf = buf.split("\n")
    for line in lines:
        print(line)
        left -= 1
sys.exit(1 if left else 0)
