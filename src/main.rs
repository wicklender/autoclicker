use clap::Parser;
use theclicker::{Args, TheClicker};

fn main() {
    // First, so that it covers every later step.
    theclicker::die_with_parent_if_requested();
    TheClicker::new(Args::parse()).main_loop();
}
