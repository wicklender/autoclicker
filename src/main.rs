mod gui;

use clap::Parser;
use theclicker::{Args, TheClicker};

fn main() {
    // First, so that it covers every later step.
    theclicker::die_with_parent_if_requested();

    let Args {
        debug,
        beep,
        command,
    } = Args::parse();
    match command {
        Some(command) => TheClicker::new(debug, beep, command).main_loop(),
        None => gui::run(debug, beep),
    }
}
