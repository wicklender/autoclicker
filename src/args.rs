use clap::Parser;

use crate::timing::DEFAULT_INTERVAL_US;

#[derive(clap::Subcommand, Debug)]
pub enum Command {
    /// Autoclick using bindings on an input device
    Run {
        /// Device name or path when the first character is `/`
        /// (first looks for exact match, then takes the first device that contains the name)
        #[arg(short = 'd')]
        device_query: String,

        /// Bind left autoclicker to keycode
        /// Mouse: 275 ButtonSide
        /// Keyboard: 26 LeftBrace
        #[arg(short)]
        left_bind: Option<u16>,

        /// Bind middle autoclicker to keycode
        /// Mouse: 274 ButtonMiddle
        /// Keyboard: 43 Backslash
        #[arg(short)]
        middle_bind: Option<u16>,

        /// Bind right autoclicker to keycode
        /// Mouse: 276 ButtonExtra
        /// Keyboard: 27 RightBrace
        #[arg(short)]
        right_bind: Option<u16>,

        /// Bind lock/unlock to keycode
        /// Mouse: 274 ButtonMiddle
        /// With this you can bind to the left, middle and right button, and the bindings will only be used when is unlocked.
        /// Useful for mouses without side buttons.
        #[arg(short = 'T')]
        lock_unlock_bind: Option<u16>,

        /// Hold mode, when a keybind is pressed the autoclicker will be active until the keybind release
        #[arg(short = 'H', default_value_t = false)]
        hold: bool,

        /// This will grab the device,
        #[arg(long, default_value_t = false)]
        grab: bool,

        /// Interval in microseconds: delay after release, before the next press
        #[arg(short, value_name = "US", default_value_t = DEFAULT_INTERVAL_US)]
        cooldown: u64,

        /// Jitter (std. dev.) of the interval, in microseconds
        #[arg(short, value_name = "US", default_value_t = 0)]
        jitter: u64,

        /// Hold time in microseconds, between press and release.
        /// Interval + hold must be at least 100
        #[arg(short = 'C', value_name = "US", default_value_t = 0)]
        cooldown_press_release: u64,
    },
    /// Autoclick using a legacy PS/2 device (/dev/input/mouseN)
    RunLegacy {
        /// Device name or path when the first character is `/`
        /// (first looks for exact match, then takes the first device that contains the name)
        #[arg(short = 'd')]
        device_query: String,

        /// Interval in microseconds: delay after release, before the next press
        #[arg(short, value_name = "US", default_value_t = DEFAULT_INTERVAL_US)]
        cooldown: u64,

        /// Jitter (std. dev.) of the interval, in microseconds
        #[arg(short, value_name = "US", default_value_t = 0)]
        jitter: u64,

        /// Hold time in microseconds, between press and release.
        /// Interval + hold must be at least 100
        #[arg(short = 'C', value_name = "US", default_value_t = 0)]
        cooldown_press_release: u64,
    },
}

#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
pub struct Args {
    #[arg(long, default_value_t = false)]
    pub debug: bool,

    /// Beep when the autoclicker state changes
    #[arg(long, default_value_t = false)]
    pub beep: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    fn parse(args: &[&str]) -> Result<Args, clap::Error> {
        Args::try_parse_from(std::iter::once("theclicker").chain(args.iter().copied()))
    }

    #[test]
    fn definition_is_consistent() {
        Args::command().debug_assert();
    }

    #[test]
    fn timing_defaults_are_microseconds() {
        let args = parse(&["run", "-d", "x"]).unwrap();
        let Some(Command::Run {
            cooldown,
            cooldown_press_release,
            jitter,
            ..
        }) = args.command
        else {
            panic!("expected run");
        };
        assert_eq!((cooldown, cooldown_press_release, jitter), (25_000, 0, 0));
    }

    #[test]
    fn run_accepts_timing_and_bindings() {
        let args = parse(&[
            "run", "-d", "x", "-c100", "-C", "50", "-j10", "-l275", "-m274", "-r276", "-T1", "-H",
            "--grab",
        ])
        .unwrap();
        let Some(Command::Run {
            left_bind,
            middle_bind,
            right_bind,
            lock_unlock_bind,
            hold,
            grab,
            cooldown,
            cooldown_press_release,
            jitter,
            ..
        }) = args.command
        else {
            panic!("expected run");
        };
        assert_eq!(
            (left_bind, middle_bind, right_bind, lock_unlock_bind),
            (Some(275), Some(274), Some(276), Some(1))
        );
        assert!(hold && grab);
        assert_eq!((cooldown, cooldown_press_release, jitter), (100, 50, 10));
    }

    #[test]
    fn run_legacy_accepts_jitter() {
        let args = parse(&["run-legacy", "-d", "x", "-c", "500", "-j", "20"]).unwrap();
        let Some(Command::RunLegacy {
            cooldown, jitter, ..
        }) = args.command
        else {
            panic!("expected run-legacy");
        };
        assert_eq!((cooldown, jitter), (500, 20));
    }

    #[test]
    fn bad_values_are_rejected() {
        assert!(parse(&["run", "-d", "x", "-c", "-1"]).is_err());
        assert!(parse(&["run", "-d", "x", "-c", "1.5"]).is_err());
        assert!(parse(&["run", "-d", "x", "-l", "70000"]).is_err());
        assert!(parse(&["run"]).is_err());
    }

    #[test]
    fn options_without_a_subcommand_are_accepted() {
        let args = parse(&["--beep"]).unwrap();
        assert!(args.beep && args.command.is_none());
    }
}
