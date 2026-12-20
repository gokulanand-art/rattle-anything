//! Running other programs: their output is kept, their input is given or empty, and a time limit
//! ends them together with everything they started.
//!
//! Adapted from `src/process.rs` of Rust Anything, Copyright (c) 2026 Erkam Yaman, MIT License (in
//! licenses/rust-anything/LICENSE-MIT).

use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

pub struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn success(&self) -> bool {
        self.status.success()
    }
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

/// Runs `command` with nothing to read.
pub fn output(command: &mut Command, limit: Duration) -> Result<Output> {
    output_with_input(command, b"", limit)
}

/// Runs `command` with `input` on its standard input. Past `limit` the whole process group is killed
/// and the call is an error, whatever was printed by then.
pub fn output_with_input(command: &mut Command, input: &[u8], limit: Duration) -> Result<Output> {
    let name = command.get_program().to_string_lossy().into_owned();
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = spawn(command).with_context(|| format!("starting `{name}`"))?;
    let deadline = Instant::now() + limit;

    // Each stream has a thread of its own, so that a full pipe on one can't stop the others.
    let mut stdin = child.stdin.take().context("no standard input")?;
    let input = input.to_vec();
    std::thread::spawn(move || {
        // A program may end without reading everything. Its exit status says whether that was fine.
        let _ = stdin.write_all(&input);
    });
    let stdout = drain(child.stdout.take().context("no standard output")?);
    let stderr = drain(child.stderr.take().context("no standard error")?);

    let mut pause = Duration::from_micros(200);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            kill(&mut child);
            bail!("`{name}` was still running after {}", shown(limit));
        }
        std::thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(20));
    };
    // A child of the child can keep the pipes open after it. Bazel's server closes them; anything else
    // gets a moment, and then is stopped with the group.
    let grace = Duration::from_secs(2);
    let (out, err) = match (stdout.recv_timeout(grace), stderr.recv_timeout(grace)) {
        (Ok(out), Ok(err)) => (out, err),
        _ => {
            kill_group(child.id());
            bail!("`{name}` ended, but something it started kept its output open");
        }
    };
    Ok(Output {
        status,
        stdout: out,
        stderr: err,
    })
}

/// A file that was just written can still be open in a process that another thread is starting, and
/// Linux then refuses to run it. That passes by itself.
fn spawn(command: &mut Command) -> std::io::Result<Child> {
    for _ in 0..50 {
        match command.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                std::thread::sleep(Duration::from_millis(10));
            }
            other => return other,
        }
    }
    command.spawn()
}

fn drain(mut from: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        let _ = send.send(bytes);
    });
    receive
}

fn kill(child: &mut Child) {
    kill_group(child.id());
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(unix)]
fn kill_group(id: u32) {
    if let Ok(id) = libc::pid_t::try_from(id) {
        // SAFETY: `kill` takes plain integers. The group is the one this process made for its child.
        unsafe {
            libc::kill(-id, libc::SIGKILL);
        }
    }
}

#[cfg(not(unix))]
fn kill_group(_id: u32) {}

fn shown(limit: Duration) -> String {
    if limit.subsec_millis() == 0 {
        format!("{} s", limit.as_secs())
    } else {
        format!("{} ms", limit.as_millis())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }

    #[test]
    fn large_input_and_output_do_not_block_each_other() {
        let input = vec![b'x'; 3_000_000];
        let out = output_with_input(&mut sh("tee /dev/stderr"), &input, Duration::from_secs(20));
        let out = out.unwrap();
        assert_eq!((out.stdout.len(), out.stderr.len()), (3_000_000, 3_000_000));
    }

    #[test]
    fn a_program_that_reads_nothing_is_fine() {
        let input = vec![b'x'; 1_000_000];
        let out = output_with_input(&mut sh("exit 3"), &input, Duration::from_secs(20)).unwrap();
        assert_eq!(out.status.code(), Some(3));
    }

    #[test]
    fn the_time_limit_ends_the_children_too() {
        let dir = std::env::temp_dir().join(format!("rattle-anything-kill-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mark = dir.join("late");
        let script = format!("(sleep 1; touch '{}') & sleep 30", mark.display());
        let error = output(&mut sh(&script), Duration::from_millis(200));
        let error = error.err().unwrap().to_string();
        assert!(error.contains("still running after 200 ms"), "{error}");
        std::thread::sleep(Duration::from_millis(1300));
        assert!(!mark.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
