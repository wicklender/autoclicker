//! Runs the engine as a child process: this same binary with `run` or
//! `run-legacy`.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::process::CommandExt,
    process::{Child, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
};

use theclicker::PARENT_PID_ENV;

use super::settings::strip_ansi;

pub enum Output {
    Beep,
    Active(String),
    Error(String),
}

pub struct Engine {
    child: Child,
    output: Receiver<Output>,
    readers: Vec<JoinHandle<()>>,
}

impl Engine {
    /// Call from the main thread only: the kernel kills the child when the
    /// thread that spawned it exits.
    pub fn start(args: &[String], debug: bool) -> io::Result<Self> {
        // /proc/self/exe stays valid even if the binary on disk was replaced.
        let mut child = Command::new("/proc/self/exe")
            .arg0("theclicker")
            .args(args)
            .env(PARENT_PID_ENV, std::process::id().to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let (sender, output) = mpsc::channel();
        let mut readers = Vec::new();
        if let Some(pipe) = child.stdout.take() {
            let sender = sender.clone();
            readers.push(thread::spawn(move || read_stdout(pipe, &sender, debug)));
        }
        if let Some(pipe) = child.stderr.take() {
            readers.push(thread::spawn(move || read_stderr(pipe, &sender)));
        }

        Ok(Self {
            child,
            output,
            readers,
        })
    }

    pub fn try_recv(&self) -> Option<Output> {
        self.output.try_recv().ok()
    }

    /// The exit status once the child has ended. From then on all of its
    /// output is waiting in `try_recv`.
    pub fn finished(&mut self) -> Option<ExitStatus> {
        let status = self.child.try_wait().ok().flatten()?;
        self.join_readers();
        Some(status)
    }

    /// Kills and reaps the child. The kernel then releases the grab and removes
    /// the virtual device, releasing any button it still held.
    pub fn stop(&mut self) {
        // Both fail harmlessly if the child has already ended.
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.join_readers();
    }

    fn join_readers(&mut self) {
        for reader in self.readers.drain(..) {
            let _ = reader.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Reads until the pipe closes. It must keep draining, or the child would block.
fn lines(pipe: impl Read) -> impl Iterator<Item = String> {
    BufReader::new(pipe)
        .split(b'\n')
        .map_while(Result::ok)
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

fn read_stdout(pipe: impl Read, sender: &Sender<Output>, debug: bool) {
    for line in lines(pipe) {
        if debug || line.starts_with("Using args:") {
            // Ignore a closed terminal.
            let _ = writeln!(io::stdout(), "{line}");
        }
        if line.contains('\x07') {
            let _ = sender.send(Output::Beep);
        }
        let text = strip_ansi(&line);
        if text.starts_with("Active:") {
            let _ = sender.send(Output::Active(text));
        }
    }
}

fn read_stderr(pipe: impl Read, sender: &Sender<Output>) {
    for line in lines(pipe) {
        let _ = writeln!(io::stderr(), "{line}");
        let text = strip_ansi(&line);
        if !text.trim().is_empty() {
            let _ = sender.send(Output::Error(text));
        }
    }
}
