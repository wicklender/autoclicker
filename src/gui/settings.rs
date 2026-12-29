//! What the window holds, turned into arguments for the child process.

use theclicker::timing;

pub const BIND_NAMES: [&str; 4] = ["Left", "Middle", "Right", "Lock/unlock"];
const BIND_FLAGS: [&str; 4] = ["-l", "-m", "-r", "-T"];

pub struct Settings {
    pub device: String,
    pub legacy: bool,
    /// Left, middle, right, lock/unlock.
    pub binds: [Option<u16>; 4],
    pub hold_mode: bool,
    pub grab: bool,
    pub interval_us: u64,
    pub hold_us: u64,
    pub jitter_us: u64,
    pub beep: bool,
    pub debug: bool,
}

impl Settings {
    pub fn check(&self) -> Result<(), String> {
        timing::validate(self.interval_us, self.hold_us, self.jitter_us)
            .map_err(|err| err.to_string())?;
        if !self.legacy && self.binds[..3].iter().all(Option::is_none) {
            return Err("capture a binding for left, middle or right first".to_owned());
        }
        Ok(())
    }

    pub fn to_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        if self.debug {
            args.push("--debug".to_owned());
        }
        if self.beep {
            args.push("--beep".to_owned());
        }
        let subcommand = if self.legacy { "run-legacy" } else { "run" };
        args.push(subcommand.to_owned());

        for (flag, value) in [
            ("-d", self.device.clone()),
            ("-c", self.interval_us.to_string()),
            ("-C", self.hold_us.to_string()),
            ("-j", self.jitter_us.to_string()),
        ] {
            args.push(flag.to_owned());
            args.push(value);
        }

        // run-legacy has fixed buttons and cannot grab.
        if !self.legacy {
            for (flag, bind) in BIND_FLAGS.into_iter().zip(self.binds) {
                if let Some(code) = bind {
                    args.push(flag.to_owned());
                    args.push(code.to_string());
                }
            }
            if self.hold_mode {
                args.push("-H".to_owned());
            }
            if self.grab {
                args.push("--grab".to_owned());
            }
        }
        args
    }
}

pub fn parse_us(name: &str, text: &str) -> Result<u64, String> {
    text.trim()
        .parse()
        .map_err(|_| format!("{name} must be a whole number of microseconds (got {text:?})"))
}

/// FLTK gives `/ \ | & _ @` special meanings in menu labels.
pub fn menu_label(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            '/' | '\\' | '|' | '_' | '@' => ' ',
            '&' => '+',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect()
}

/// Removes terminal colour sequences and bells.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => {
                if chars.next() == Some('[') {
                    for end in chars.by_ref() {
                        if end.is_ascii_alphabetic() {
                            break;
                        }
                    }
                }
            }
            '\x07' => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use clap::Parser;
    use theclicker::{Args, Command};

    use super::*;

    fn settings() -> Settings {
        Settings {
            device: "/dev/input/event5".to_owned(),
            legacy: false,
            binds: [Some(275), None, Some(276), Some(274)],
            hold_mode: true,
            grab: true,
            interval_us: 1_000,
            hold_us: 200,
            jitter_us: 50,
            beep: true,
            debug: false,
        }
    }

    fn parse(settings: &Settings) -> Args {
        Args::try_parse_from(std::iter::once("theclicker".to_owned()).chain(settings.to_args()))
            .unwrap()
    }

    #[test]
    fn arguments_round_trip_through_the_parser() {
        let args = parse(&settings());
        assert!(args.beep && !args.debug);
        let Some(Command::Run {
            device_query,
            left_bind,
            middle_bind,
            right_bind,
            lock_unlock_bind,
            hold,
            grab,
            cooldown,
            jitter,
            cooldown_press_release,
        }) = args.command
        else {
            panic!("expected run");
        };
        assert_eq!(device_query, "/dev/input/event5");
        assert_eq!(
            (left_bind, middle_bind, right_bind, lock_unlock_bind),
            (Some(275), None, Some(276), Some(274))
        );
        assert!(hold && grab);
        assert_eq!(
            (cooldown, cooldown_press_release, jitter),
            (1_000, 200, 50)
        );
    }

    #[test]
    fn legacy_mode_sends_timing_only() {
        let args = parse(&Settings {
            legacy: true,
            ..settings()
        });
        assert!(matches!(
            args.command,
            Some(Command::RunLegacy {
                cooldown: 1_000,
                jitter: 50,
                cooldown_press_release: 200,
                ..
            })
        ));
    }

    #[test]
    fn check_rejects_bad_timing_and_missing_bindings() {
        assert!(settings().check().is_ok());

        let too_fast = Settings {
            interval_us: 10,
            hold_us: 0,
            ..settings()
        };
        assert!(too_fast.check().is_err());

        let only_lock = Settings {
            binds: [None, None, None, Some(274)],
            ..settings()
        };
        assert!(only_lock.check().is_err());
    }

    #[test]
    fn number_fields_are_validated() {
        assert_eq!(parse_us("Interval", " 100 "), Ok(100));
        assert!(parse_us("Interval", "").is_err());
        assert!(parse_us("Interval", "-5").is_err());
        assert!(parse_us("Interval", "1.5").is_err());
    }

    #[test]
    fn labels_and_terminal_codes_are_cleaned() {
        assert_eq!(menu_label("A/B|C_D&E"), "A B C D+E");
        assert_eq!(strip_ansi("\x07\x1b[1;31mError\x1b[22;39m"), "Error");
    }
}
