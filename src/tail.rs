use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::SystemTime,
};

const CHUNK: usize = 512 * 1024;
const MAX_LINE: usize = 65536;

#[derive(Default)]
pub struct Batch {
    pub reset: bool,
    pub lines: Vec<(String, bool)>,
    pub more: bool,
}

pub struct Tail {
    dir: PathBuf,
    earliest: SystemTime,
    active: Option<(SystemTime, PathBuf)>,
    offset: u64,
    seed: bool,
    history_end: u64,
    carry: Vec<u8>,
    discard: bool,
}

impl Tail {
    pub fn new(dir: &Path, earliest: SystemTime, seed: bool) -> Self {
        Self {
            dir: dir.into(),
            earliest,
            active: None,
            offset: 0,
            seed,
            history_end: 0,
            carry: vec![],
            discard: false,
        }
    }

    fn latest(&self) -> io::Result<Option<(SystemTime, PathBuf)>> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        Ok(entries
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let file_name = entry.file_name();
                let name = file_name.to_str()?;
                if !name.starts_with("output_log_") || !name.ends_with(".txt") {
                    return None;
                }
                let path = entry.path();
                let meta = fs::symlink_metadata(&path).ok()?;
                let created = meta.created().ok()?;
                (meta.is_file() && created >= self.earliest).then_some((created, path))
            })
            .max())
    }

    pub fn poll(&mut self) -> io::Result<Batch> {
        let mut batch = Batch::default();
        let Some(latest) = self.latest()? else {
            self.seed = false;
            return Ok(batch);
        };
        if self.active.as_ref().is_some_and(|last| &latest < last) {
            return Ok(batch);
        }
        let mut file = File::open(&latest.1)?;
        let len = file.metadata()?.len();
        if Some(&latest) != self.active.as_ref() || len < self.offset {
            self.active = Some(latest);
            batch.reset = true;
            self.offset = 0;
            self.carry.clear();
            self.discard = false;
            self.history_end = if self.seed { len } else { 0 };
            self.seed = false;
        }
        if self.offset == len {
            return Ok(batch);
        }
        file.seek(SeekFrom::Start(self.offset))?;
        let size = usize::try_from((len - self.offset).min(CHUNK as u64)).unwrap_or(CHUNK);
        let mut bytes = vec![0u8; size];
        let read = file.read(&mut bytes)?;
        bytes.truncate(read);
        if bytes.is_empty() {
            return Ok(batch);
        }
        for part in bytes.split_inclusive(|b| *b == b'\n') {
            self.offset += part.len() as u64;
            if self.carry.len() + part.len() > MAX_LINE + 2 {
                self.discard = true;
            }
            if !self.discard {
                self.carry.extend_from_slice(part);
            }
            if part.last() == Some(&b'\n') {
                if !self.discard
                    && let Ok(line) = std::str::from_utf8(&self.carry)
                {
                    let line = line.trim_end_matches(['\r', '\n']);
                    if !line.is_empty() && line.len() <= MAX_LINE {
                        batch
                            .lines
                            .push((line.to_owned(), self.offset <= self.history_end));
                    }
                }
                self.carry.clear();
                self.discard = false;
            }
        }
        batch.more = self.offset < len;
        Ok(batch)
    }
}
