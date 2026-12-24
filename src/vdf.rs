use crate::{
    config::{atomic_write, read_bounded},
    links::Launch,
};
use std::{
    io::{self, Write},
    ops::Range,
    path::Path,
};
use tempfile::NamedTempFile;

const LIMIT: usize = 32 * 1024 * 1024;
const FORMAT: &str = "Steam’s localconfig.vdf has an unexpected format.";
const MISSING: &str = "Open VRChat from Steam once, then try again.";

struct Reader<'config> {
    text: &'config str,
    pos: usize,
    close: Option<usize>,
    options: Option<Range<usize>>,
}

impl Reader<'_> {
    fn token(&mut self) -> Result<Option<Range<usize>>, &'static str> {
        let bytes = self.text.as_bytes();
        while self.pos < bytes.len() {
            let start = self.pos;
            self.pos += 1;
            match bytes[start] {
                b if b.is_ascii_whitespace() => continue,
                b'/' if bytes.get(self.pos) == Some(&b'/') => {
                    while self.pos < bytes.len() && bytes[self.pos] != b'\n' {
                        self.pos += 1;
                    }
                }
                b'{' | b'}' => return Ok(Some(start..self.pos)),
                b'"' => {
                    while self.pos < bytes.len() {
                        let b = bytes[self.pos];
                        self.pos += 1;
                        if b == b'\\' {
                            if self.pos >= bytes.len() {
                                return Err(FORMAT);
                            }
                            self.pos += 1;
                            continue;
                        }
                        if b == b'"' {
                            return Ok(Some(start..self.pos));
                        }
                    }
                    return Err(FORMAT);
                }
                _ => {
                    while self.pos < bytes.len()
                        && !bytes[self.pos].is_ascii_whitespace()
                        && !matches!(bytes[self.pos], b'{' | b'}' | b'"')
                    {
                        self.pos += 1;
                    }
                    return Ok(Some(start..self.pos));
                }
            }
        }
        Ok(None)
    }

    fn scan(&mut self) -> Result<usize, &'static str> {
        let mut stack: Vec<&str> = Vec::new();
        let mut app_depth = None;
        let mut steam_match = false;
        while let Some(key) = self.token()? {
            let name = &self.text[key.clone()];
            if name == "}" {
                if app_depth == Some(stack.len()) {
                    self.close = Some(key.start);
                    app_depth = None;
                }
                stack.pop().ok_or(FORMAT)?;
                continue;
            }
            if name == "{" {
                return Err(FORMAT);
            }
            let name = name.trim_matches('"');
            let value = self.token()?.ok_or(FORMAT)?;
            let text = &self.text[value.clone()];
            if text == "}" {
                return Err(FORMAT);
            }
            if app_depth == Some(stack.len()) && name.eq_ignore_ascii_case("LaunchOptions") {
                if !text.starts_with('"') || self.options.is_some() {
                    return Err(FORMAT);
                }
                self.options = Some(value.start + 1..value.end - 1);
            }
            if text == "{" {
                if name == "438100" && stack.last().is_some_and(|k| k.eq_ignore_ascii_case("apps"))
                {
                    let canonical = stack.len() >= 4
                        && stack[stack.len() - 4].eq_ignore_ascii_case("Software")
                        && stack[stack.len() - 3].eq_ignore_ascii_case("Valve")
                        && stack[stack.len() - 2].eq_ignore_ascii_case("Steam");
                    if canonical {
                        if steam_match {
                            return Err(FORMAT);
                        }
                        steam_match = true;
                        self.close = None;
                        self.options = None;
                        app_depth = Some(stack.len() + 1);
                    } else if !steam_match {
                        if app_depth.is_some() || self.close.is_some() {
                            return Err(FORMAT);
                        }
                        app_depth = Some(stack.len() + 1);
                    }
                }
                stack.push(name);
            }
        }
        if !stack.is_empty() {
            return Err(FORMAT);
        }
        self.close.ok_or(MISSING)
    }
}

fn replace_link(options: &str, url: &str) -> String {
    let mut flags = String::new();
    let mut cursor = 0;
    let mut command_end = None;
    let mut inside = false;
    let mut start = None;
    for (pos, c) in options
        .char_indices()
        .chain(std::iter::once((options.len(), ' ')))
    {
        if c == '"' {
            inside = !inside;
        }
        if c.is_whitespace() && (!inside || pos == options.len()) {
            if let Some(left) = start.take() {
                let raw: &str = &options[left..pos];
                let arg = raw
                    .strip_prefix("\\\"")
                    .and_then(|s| s.strip_suffix("\\\""))
                    .unwrap_or(raw);
                if arg.eq_ignore_ascii_case("%command%") {
                    command_end = Some(pos);
                } else if arg
                    .get(..9)
                    .is_some_and(|s| s.eq_ignore_ascii_case("vrchat://"))
                {
                    if cursor == 0 {
                        flags.push_str(&options[cursor..left]);
                        if raw == arg {
                            flags.push_str(url);
                        } else {
                            flags.push_str(&format!("\\\"{url}\\\""));
                        }
                    } else {
                        let gap = options[cursor..left].trim_end();
                        if !gap.is_empty() {
                            flags.push_str(gap);
                        }
                    }
                    cursor = pos;
                }
            }
        } else if start.is_none() {
            start = Some(pos);
        }
    }
    flags.push_str(&options[cursor..]);
    if cursor != 0 {
        flags
    } else if let Some(pos) = command_end {
        flags.insert_str(pos, &format!(" {url}"));
        flags
    } else if flags.trim().is_empty() {
        url.to_owned()
    } else {
        format!("{url} {}", flags.trim())
    }
}

pub fn update(input: &str, link: &Launch) -> Result<String, &'static str> {
    let mut reader = Reader {
        text: input,
        pos: usize::from(input.starts_with('\u{feff}')) * 3,
        close: None,
        options: None,
    };
    let close = reader.scan()?;
    let mut result = input.to_owned();
    let url = link.url();
    if let Some(range) = reader.options {
        result.replace_range(range.clone(), &replace_link(&input[range], &url));
    } else {
        let line_start = input[..close].rfind('\n').map_or(0, |p| p + 1);
        let indent = &input[line_start..close];
        let newline = if input.contains("\r\n") { "\r\n" } else { "\n" };
        if indent.trim().is_empty() {
            result.insert_str(
                line_start,
                &format!("{indent}\t\"LaunchOptions\"\t\t\"{url}\"{newline}"),
            );
        } else {
            result.insert_str(close, &format!(" \"LaunchOptions\" \"{url}\" "));
        }
    }
    Ok(result)
}

pub fn needs_change(path: &Path, link: &Launch) -> io::Result<bool> {
    let current = read_bounded(path, LIMIT)?;
    Ok(update(&current, link).map_err(io::Error::other)? != current)
}

pub fn apply(path: &Path, link: &Launch) -> io::Result<bool> {
    let current = read_bounded(path, LIMIT)?;
    let updated = update(&current, link).map_err(io::Error::other)?;
    if current == updated {
        return Ok(false);
    }
    let mut backup = NamedTempFile::new_in(path.parent().ok_or_else(|| io::Error::other(FORMAT))?)?;
    backup.write_all(current.as_bytes())?;
    backup.as_file().sync_all()?;
    if let Err(e) = backup.persist_noclobber(path.with_extension("vdf.vrctogether.bak"))
        && e.error.kind() != io::ErrorKind::AlreadyExists
    {
        return Err(e.error);
    }
    if read_bounded(path, LIMIT)? != current {
        return Err(io::Error::other("Steam changed the file."));
    }
    atomic_write(path, updated.as_bytes())?;
    Ok(true)
}
