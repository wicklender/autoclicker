#!/usr/bin/env python3
"""Measure TheClicker on a real Linux machine. Standard library only.

  scripts/bench.py timing [--binary PATH] [--seconds N]
  scripts/bench.py footprint --before PATH --after PATH

Needs read access to /dev/input/event* and write access to /dev/uinput.
The clicker is triggered by a virtual F24 key, and its virtual device is
grabbed first, so the measured clicks do not reach the desktop.
"""

import argparse
import fcntl
import glob
import os
import select
import shutil
import statistics
import struct
import subprocess
import sys
import tempfile
import time

UI_SET_EVBIT = 0x40045564
UI_SET_KEYBIT = 0x40045565
UI_DEV_SETUP = 0x405C5503
UI_DEV_CREATE = 0x5501
UI_DEV_DESTROY = 0x5502
EVIOCGRAB = 0x40044590
EVIOCSCLOCKID = 0x400445A0
CLOCK_MONOTONIC = 1

EV_SYN, EV_KEY = 0, 1
SYN_REPORT, SYN_DROPPED = 0, 3
BTN_LEFT = 272
KEY_F24 = 194
EVENT = struct.Struct("llHHi")  # struct input_event on 64-bit Linux


def event_nodes(name):
    """Paths of the input devices called `name`."""
    found = set()
    for path in glob.glob("/sys/class/input/event*/device/name"):
        try:
            with open(path) as file:
                if file.read().strip() == name:
                    found.add("/dev/input/" + path.split("/")[4])
        except OSError:
            pass
    return found


def open_new_node(name, before, process=None, timeout=10.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        for node in event_nodes(name) - before:
            try:
                return os.open(node, os.O_RDONLY | os.O_NONBLOCK), node
            except OSError:
                pass  # udev has not set the permissions yet
        if process is not None and process.poll() is not None:
            break
        time.sleep(0.05)
    sys.exit(f"device {name!r} did not appear, or is not readable")


class Trigger:
    """A virtual keyboard with a single F24 key."""

    NAME = "theclicker-bench-trigger"

    def __enter__(self):
        before = event_nodes(self.NAME)
        self.fd = os.open("/dev/uinput", os.O_WRONLY)
        fcntl.ioctl(self.fd, UI_SET_EVBIT, EV_KEY)
        fcntl.ioctl(self.fd, UI_SET_KEYBIT, KEY_F24)
        setup = struct.pack("HHHH80sI", 3, 1, 1, 1, self.NAME.encode(), 0)
        fcntl.ioctl(self.fd, UI_DEV_SETUP, setup)
        fcntl.ioctl(self.fd, UI_DEV_CREATE)
        node, self.path = open_new_node(self.NAME, before)
        os.close(node)
        return self

    def key(self, value):
        os.write(self.fd, EVENT.pack(0, 0, EV_KEY, KEY_F24, value))
        os.write(self.fd, EVENT.pack(0, 0, EV_SYN, SYN_REPORT, 0))

    def __exit__(self, *_):
        fcntl.ioctl(self.fd, UI_DEV_DESTROY)
        os.close(self.fd)


def read_events(fd, seconds):
    events = []
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if select.select([fd], [], [], 0.1)[0]:
            events.extend(EVENT.iter_unpack(os.read(fd, EVENT.size * 64)))
    return events


def analyse(events):
    """Left button (holds, intervals, drops); durations in microseconds."""
    holds, intervals, drops = [], [], 0
    pressed = released = None
    skipping = False
    for sec, usec, kind, code, value in events:
        if kind == EV_SYN and code == SYN_DROPPED:
            # The reader fell behind: never measure across a gap.
            drops += 1
            skipping = True
            pressed = released = None
            continue
        if skipping:
            skipping = not (kind == EV_SYN and code == SYN_REPORT)
            continue
        if kind != EV_KEY or code != BTN_LEFT:
            continue
        stamp = sec * 1_000_000 + usec
        if value == 1:
            if released is not None:
                intervals.append(stamp - released)
            pressed, released = stamp, None
        elif value == 0:
            if pressed is not None:
                holds.append(stamp - pressed)
            pressed, released = None, stamp
    return holds, intervals, drops


def summary(values):
    if not values:
        return "no samples"
    ordered = sorted(values)
    p99 = ordered[min(len(ordered) - 1, len(ordered) * 99 // 100)]
    return (
        f"n={len(values):<6} median={statistics.median(ordered):<9.1f}"
        f"mean={statistics.fmean(values):<9.1f}sd={statistics.pstdev(values):<8.1f}"
        f"min={ordered[0]:<7} p99={p99:<7} max={ordered[-1]}"
    )


def run_case(binary, trigger, interval, hold, jitter, seconds):
    before = event_nodes("TheClicker")
    command = [binary, "run", "-d", trigger.path, "-l", str(KEY_F24), "-H",
               "-c", str(interval), "-C", str(hold), "-j", str(jitter)]
    process = subprocess.Popen(command, stdout=subprocess.DEVNULL)
    fd = None
    try:
        fd, _ = open_new_node("TheClicker", before, process)
        fcntl.ioctl(fd, EVIOCGRAB, 1)  # must succeed before any click
        fcntl.ioctl(fd, EVIOCSCLOCKID, struct.pack("i", CLOCK_MONOTONIC))
        time.sleep(0.2)
        trigger.key(1)
        events = read_events(fd, seconds)
        trigger.key(0)
        read_events(fd, 0.2)
    finally:
        # Kill while still grabbed, then close.
        process.kill()
        process.wait()
        if fd is not None:
            os.close(fd)
    return analyse(events)


def timing(args):
    cases = [(n, h, 0) for n in (100, 1000, 25000) for h in (0, n)]
    cases.append((25000, 0, 2000))
    with Trigger() as trigger:
        for interval, hold, jitter in cases:
            holds, intervals, drops = run_case(
                args.binary, trigger, interval, hold, jitter, args.seconds)
            print(f"requested interval={interval} hold={hold} jitter={jitter} (µs)"
                  f"  dropped buffers={drops}")
            print(f"  measured interval  {summary(intervals)}")
            print(f"  measured hold      {summary(holds)}")


def size_of(path):
    text = f"{os.path.getsize(path)} bytes"
    if shutil.which("strip"):
        with tempfile.TemporaryDirectory() as directory:
            copy = shutil.copy(path, os.path.join(directory, "stripped"))
            subprocess.run(["strip", copy], check=True)
            text += f" ({os.path.getsize(copy)} after strip)"
    return text


def idle_memory(command):
    process = subprocess.Popen(command, stdout=subprocess.DEVNULL)
    try:
        time.sleep(3)
        if process.poll() is not None:
            return f"not measured: exited with code {process.returncode}"
        values = {}
        with open(f"/proc/{process.pid}/smaps_rollup") as file:
            for line in file:
                key, _, rest = line.partition(":")
                if key in ("Rss", "Pss"):
                    values[key] = int(rest.split()[0])
        return f"RSS {values['Rss']} KiB, PSS {values['Pss']} KiB"
    finally:
        process.kill()
        process.wait()


def footprint(args):
    print(f"size before: {size_of(args.before)}")
    print(f"size after:  {size_of(args.after)}")
    with Trigger() as trigger:
        run = ["run", "-d", trigger.path, "-l", str(KEY_F24)]
        print(f"idle CLI before: {idle_memory([args.before, *run])}")
        print(f"idle CLI after:  {idle_memory([args.after, *run])}")
    print(f"idle window after: {idle_memory([args.after])}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    timing_parser = commands.add_parser("timing")
    timing_parser.add_argument("--binary", default="target/release/theclicker")
    timing_parser.add_argument("--seconds", type=float, default=5.0)
    timing_parser.set_defaults(run=timing)
    footprint_parser = commands.add_parser("footprint")
    footprint_parser.add_argument("--before", required=True)
    footprint_parser.add_argument("--after", required=True)
    footprint_parser.set_defaults(run=footprint)
    args = parser.parse_args()

    try:
        os.close(os.open("/dev/uinput", os.O_WRONLY))
    except OSError as error:
        sys.exit(f"cannot open /dev/uinput: {error}. See README: Permissions.")
    args.run(args)


if __name__ == "__main__":
    main()
