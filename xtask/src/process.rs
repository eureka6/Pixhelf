use std::{
    path::Path,
    process::{Child, Command, ExitStatus},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

#[cfg(feature = "cli")]
use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::Stdio,
};

use anyhow::{Context, Result, ensure};

static CANCELLED: AtomicBool = AtomicBool::new(false);

pub fn cancel() {
    CANCELLED.store(true, Ordering::Relaxed);
}
pub fn cancelled() -> bool {
    CANCELLED.load(Ordering::Relaxed)
}
pub fn check_cancelled() -> Result<()> {
    ensure!(!cancelled(), "interrupted");
    Ok(())
}

pub struct ManagedChild(Child);

impl ManagedChild {
    pub fn spawn(command: &mut Command) -> Result<Self> {
        check_cancelled()?;
        #[cfg(all(unix, feature = "cli"))]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        Ok(Self(command.spawn().with_context(|| {
            format!("start {:?}", command.get_program())
        })?))
    }

    pub fn poll(&mut self) -> Result<Option<ExitStatus>> {
        Ok(self.0.try_wait()?)
    }

    pub fn wait(&mut self) -> Result<ExitStatus> {
        loop {
            check_cancelled()?;
            if let Some(status) = self.poll()? {
                return Ok(status);
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    pub fn stop(&mut self) {
        if matches!(self.0.try_wait(), Ok(Some(_))) {
            return;
        }
        #[cfg(all(unix, feature = "cli"))]
        if let Some(pid) = rustix::process::Pid::from_raw(self.0.id() as i32) {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::TERM);
        }
        #[cfg(not(all(unix, feature = "cli")))]
        let _ = self.0.kill();
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if matches!(self.0.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        #[cfg(all(unix, feature = "cli"))]
        if let Some(pid) = rustix::process::Pid::from_raw(self.0.id() as i32) {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for ManagedChild {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn run(command: &mut Command) -> Result<()> {
    let status = ManagedChild::spawn(command)?.wait()?;
    ensure!(
        status.success(),
        "{:?} failed: {status}",
        command.get_program()
    );
    Ok(())
}

pub fn cargo(root: &Path) -> Command {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command.current_dir(root);
    command
}

#[cfg(feature = "cli")]
pub fn build_backend(root: &Path, release: bool) -> Result<PathBuf> {
    let mut command = cargo(root);
    command.args([
        "build",
        "--locked",
        "--features",
        "external-frontend",
        "--message-format=json-render-diagnostics",
    ]);
    if release {
        command.arg("--release");
    }
    command.stdout(Stdio::piped());
    let mut child = ManagedChild::spawn(&mut command)?;
    let stdout = child.0.stdout.take().context("Cargo output")?;
    let reader = thread::spawn(move || -> Result<Option<PathBuf>> {
        let mut executable = None;
        for line in BufReader::new(stdout).lines() {
            let line = line?;
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) {
                if value["reason"] == "compiler-artifact"
                    && value["target"]["name"] == "pixhelf"
                    && let Some(path) = value["executable"].as_str()
                {
                    executable = Some(PathBuf::from(path));
                }
            } else {
                eprintln!("{line}");
            }
        }
        Ok(executable)
    });
    let result = child.wait();
    if result.is_err() {
        child.stop();
    }
    let executable = reader
        .join()
        .map_err(|_| anyhow::anyhow!("Cargo output reader failed"))??;
    ensure!(result?.success(), "backend build failed");
    executable.context("Cargo did not produce the pixhelf executable")
}
