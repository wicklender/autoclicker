# Testing

**Status:** none of the Rust code in this fork has been compiled or run. It was
written in an environment with no Rust toolchain, no package downloads and no
input devices. Start with step 1 and expect that something may need fixing.

## 1. Build and automated checks

The first build needs network access and adds `fltk` to `Cargo.lock`.

```sh
cargo build --release
cargo clippy --all-targets -- -D warnings
cargo test
git status        # commit the updated Cargo.lock once everything passes
```

The tests need no input devices or display.

## 2. Measurements

Set up permissions first (see the README). `footprint` also needs a desktop
session, and `python3`.

```sh
python3 scripts/bench.py timing

git worktree add ../theclicker-before upstream-0.4.0
(cd ../theclicker-before && cargo build --release)
python3 scripts/bench.py footprint \
  --before ../theclicker-before/target/release/theclicker \
  --after target/release/theclicker
```

`timing` prints requested and measured values for 100, 1000 and 25000 µs, with
hold at 0 and at the same value, plus one jitter case. It reads the event
timestamps of the virtual device. "Dropped buffers" above 0 means the script
could not keep up; those gaps are left out of the figures.

## 3. Manual checklist

Run as your normal user. To watch what the clicker emits, use
`sudo libinput debug-events` or `sudo evtest` (pick `TheClicker`).

Window and devices
- [ ] It opens on Wayland, and on X11 (`FLTK_BACKEND=x11 theclicker`).
- [ ] The list shows your devices; Refresh picks up a newly plugged one.
- [ ] Legacy mode lists `mouseN` nodes and disables bindings and grab.
- [ ] Without device permissions, a readable error appears.

Capture
- [ ] A mouse side button and a keyboard key can each be captured.
- [ ] Left Ctrl and C are refused.
- [ ] Cancel, Esc and the 10 s timeout each end capture, and the device works
      normally afterwards.
- [ ] Tab to Capture and press Space: no key stays stuck.

Clicking
- [ ] Toggle, hold mode and lock/unlock work for left, middle and right.
- [ ] Holding a bound keyboard key in toggle mode does not flicker on and off.
- [ ] The status line follows the active buttons, including middle.
- [ ] Beep is audible (it may not be, see the README).

No stuck buttons, no orphans
- [ ] Set Hold to 3000000, activate the right button, and press Stop while it
      is down: a release event appears.
- [ ] Close the window while clicking: `pgrep -af theclicker` prints nothing.
- [ ] Repeat with `kill -9` on the window's process (`pgrep -of theclicker`)
      and with Ctrl+C in its terminal.
- [ ] Unplug the device while running: an error is shown and clicking stops.

Grab mode (have a second mouse or keyboard ready)
- [ ] Unbound keys, buttons and movement still work; bound ones are hidden.
- [ ] Start it with Space on the Start button: Space does not stick.
- [ ] After Stop, the device works normally.

Command line
- [ ] `run` with your usual flags behaves as before (times in µs).
- [ ] `run-legacy -d /dev/input/mouse0` toggles; unplugging exits.
- [ ] `run -d /dev/input/mouse0` is refused with "Use the run-legacy".
- [ ] `run -d NAME` still finds a device by part of its name.
