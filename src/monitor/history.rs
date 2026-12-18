use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions, TryLockError},
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::metrics::{Sample, read};

const HISTORY_MS: u64 = 5 * 60 * 1000;
const MAX_SAMPLES: usize = 151;
const MAX_JOURNAL_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Clone, Default)]
pub(crate) struct History {
    pub samples: VecDeque<Sample>,
}

impl History {
    pub(crate) fn latest(&self) -> &Sample {
        self.samples
            .back()
            .expect("published history has a current sample")
    }

    pub(super) fn push(&mut self, sample: Sample) {
        if self.samples.back().is_some_and(|last| last.at > sample.at) {
            self.samples.clear();
        }
        if self.samples.back().is_some_and(|last| last.at == sample.at) {
            self.samples.pop_back();
        }
        let cutoff = sample.at.saturating_sub(HISTORY_MS);
        self.samples.push_back(sample);
        while self.samples.len() > MAX_SAMPLES
            || self.samples.front().is_some_and(|first| first.at < cutoff)
        {
            self.samples.pop_front();
        }
    }
}

#[derive(Deserialize, Serialize)]
struct Header {
    version: u32,
    scope: String,
}

pub(super) struct Journal {
    directory: PathBuf,
    scope: String,
    lock: Option<File>,
    appended: usize,
}

impl Journal {
    pub(super) fn new(cache: &Path) -> Self {
        // Never combine counters from different boots or network namespaces.
        let scope = if cfg!(target_os = "linux") {
            let boot = read("/proc/sys/kernel/random/boot_id").unwrap_or_default();
            let network = fs::read_link("/proc/self/ns/net").unwrap_or_default();
            format!("{boot}:{}", network.display())
        } else {
            std::env::consts::OS.to_owned()
        };
        Self {
            directory: cache.join("system"),
            scope,
            lock: None,
            appended: MAX_SAMPLES,
        }
    }

    pub(super) fn owns_lock(&self) -> bool {
        self.lock.is_some()
    }

    pub(super) fn acquire(&mut self) -> io::Result<bool> {
        if self.owns_lock() {
            return Ok(false);
        }
        fs::create_dir_all(&self.directory)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.directory.join("collector.lock"))?;
        match file.try_lock() {
            Ok(()) => {
                self.lock = Some(file);
                Ok(true)
            }
            Err(TryLockError::WouldBlock) => Ok(false),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    pub(super) fn read(&self, now: u64) -> io::Result<History> {
        let file = File::open(self.directory.join("history.jsonl"))?;
        if file.metadata()?.len() > MAX_JOURNAL_BYTES {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let header: Header = serde_json::from_str(&line)?;
        if header.version != 1 || header.scope != self.scope {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut history = History::default();
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                break;
            }
            // A concurrently appended or interrupted final line is not committed yet.
            if !line.ends_with('\n') {
                break;
            }
            if let Ok(sample) = serde_json::from_str::<Sample>(&line)
                && sample.at <= now
                && now - sample.at <= HISTORY_MS
            {
                history.push(sample);
            }
        }
        Ok(history)
    }

    pub(super) fn write(&mut self, history: &History) -> io::Result<()> {
        debug_assert!(self.owns_lock());
        let result = self.write_inner(history);
        if result.is_err() {
            self.appended = MAX_SAMPLES;
        }
        result
    }

    fn write_inner(&mut self, history: &History) -> io::Result<()> {
        let path = self.directory.join("history.jsonl");
        if self.appended >= MAX_SAMPLES {
            // Compact on takeover and every five minutes. The usual tick appends
            // one record rather than rewriting all five minutes every two seconds.
            let mut temporary = tempfile::NamedTempFile::new_in(&self.directory)?;
            serde_json::to_writer(
                &mut temporary,
                &Header {
                    version: 1,
                    scope: self.scope.clone(),
                },
            )?;
            temporary.write_all(b"\n")?;
            for sample in &history.samples {
                serde_json::to_writer(&mut temporary, sample)?;
                temporary.write_all(b"\n")?;
            }
            temporary.flush()?;
            temporary.persist(path).map_err(|error| error.error)?;
            self.appended = 0;
        } else {
            let mut bytes = serde_json::to_vec(history.latest())?;
            bytes.push(b'\n');
            OpenOptions::new()
                .append(true)
                .open(path)?
                .write_all(&bytes)?;
            self.appended += 1;
        }
        Ok(())
    }
}
