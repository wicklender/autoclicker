# TheClicker (fork with microsecond timing and a GUI)

An autoclicker for Linux that works on X11 and Wayland through uinput and evdev.

This is a fork of [konkitoman/autoclicker](https://github.com/konkitoman/autoclicker)
(TheClicker 0.4.0) by konkitoman, under the same MIT license (see `LICENSE`).

## What changed

- **Breaking:** `-c`, `-C` and `-j` are now **microseconds**, not milliseconds.
  Multiply old values by 1000: `-c25` becomes `-c25000`. An old script with a
  value of 100 or more will run 1000 times faster than before.
- A window replaces the interactive terminal prompts.
- `interval + hold` must be at least 100 µs.
- `run-legacy` accepts `-j`.

## Build

Needs Rust 1.88 or newer ([rustup](https://rustup.rs/)), CMake, Git, a C++17
compiler and the X11 and Wayland development files. Debian/Ubuntu:

```sh
sudo apt install cmake git g++ libx11-dev libxext-dev libxft-dev \
  libxinerama-dev libxcursor-dev libxrender-dev libxfixes-dev libpango1.0-dev \
  libgl1-mesa-dev libglu1-mesa-dev libwayland-dev wayland-protocols \
  libdbus-1-dev libxkbcommon-dev
```
Arch based systems:

```sh
sudo pacman -Syu --needed base-devel cmake git github-cli unzip rustup \
  libx11 libxext libxft libxinerama libxcursor libxrender libxfixes pango \
  mesa glu wayland wayland-protocols libxkbcommon dbus
rustup default stable
```

The binary is `target/release/theclicker`; `cargo install --path .` installs it.
(`cargo install theclicker` would install the original, not this fork.)

## Permissions

Do not run the window as root. Give your user access to the devices instead:

```sh
sudo usermod -aG input "$USER"
echo 'KERNEL=="uinput", SUBSYSTEM=="misc", GROUP="input", MODE="0660", OPTIONS+="static_node=uinput"' \
  | sudo tee /etc/udev/rules.d/99-theclicker-uinput.rules
echo uinput | sudo tee /etc/modules-load.d/uinput.conf
sudo modprobe uinput
sudo udevadm control --reload-rules && sudo udevadm trigger
```

Then log out and back in. **Be aware:** members of `input` can read every
keystroke and inject input, and so can any program they run.

On Bazzite, add the group with `ujust add-user-to-input-group`.

## Use

Run `theclicker` with no subcommand to open the window.

1. Choose the device that has your trigger buttons.
2. Press **Capture** next to a binding, then press and release a key or button.
   Capture ends after 10 seconds; **Cancel** or Esc stops it. Left Ctrl and C
   cannot be bound.
3. Set the timing and press **Start**. **Stop** ends the clicker.

**Hold mode** clicks while the key is held; otherwise it toggles.
**Lock/unlock** enables and disables the other bindings, which lets you bind
the normal mouse buttons. It starts locked.

**Grab mode** hides the device from the desktop and re-sends its events through
the virtual device, minus your bindings. If the desktop ignores the virtual
device, that input stops working: keep a second mouse or keyboard at hand, and
press Stop. Grab mode was tested by the original author on KDE Plasma Wayland
6.2.5 and 6.5.4. It does not forward absolute axes, so avoid it for touchpads
and tablets.

**Legacy mode** is for PS/2 devices (`/dev/input/mouseN`): left and right
toggle their clickers, and middle locks and unlocks. It starts locked.

**Beep** uses the system or terminal bell. It can be silent, especially on
Wayland when the window was not started from a terminal.

## Command line

```sh
theclicker run -d /dev/input/event5 -l 275 -r 276 -H -c 25000 -C 0
theclicker run-legacy -d /dev/input/mouse0 -c 25000 -j 2000
theclicker run --help
```

| Flag | Meaning (microseconds) | Default |
|------|------------------------|---------|
| `-c` | interval: delay after release, before the next press | 25000 |
| `-C` | hold: press to release | 0 |
| `-j` | jitter: standard deviation of the interval | 0 |

Exit codes: 1 device or uinput error, 3 device not found, 4 legacy device given
to `run`, 5 `/dev/input/mice` given to `run-legacy`, 6 bad timing, 7 the window
that started the clicker is gone.

## Timing

One click takes about `hold + interval` plus a little system overhead. The
clicking thread sets its timer slack to 1 ns (the usual default is 50 µs) and
sleeps; it never busy-waits. Accuracy still depends on your kernel and load, and
many programs miss clicks faster than 25000 µs. Measure yours with
`scripts/bench.py` (see `TESTING.md`).

Jitter follows a gamma distribution around the interval. Samples that would make
`interval + hold` shorter than 100 µs are raised, which also raises the average
when jitter is large. As in the original, the random sequence is the same on
every run and repeats after 4096 clicks.
