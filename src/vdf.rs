use crate::{
    config::{atomic_write, read_bounded},
    links::Launch,
};
use std::{
    io::{self, Write},
    ops::Range,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

pub const LAUNCH_FLAG: &str = "--launch-with-game";
const LIMIT: usize = 32 * 1024 * 1024;
const FORMAT: &str = "Steam’s localconfig.vdf has an unexpected format.";
const MISSING: &str = "Open VRChat from Steam once, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WrapperOp {
    Set(PathBuf),
    Clear,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SteamOptions {
    pub home: Option<Launch>,
    pub wrapper: Option<WrapperOp>,
}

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

fn vdf_unescape(raw: &str) -> Result<String, &'static str> {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            let next = chars.next().ok_or(FORMAT)?;
            match next {
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(c);
        }
    }
    Ok(out)
}

fn vdf_escape(text: &str) -> Result<String, &'static str> {
    if text.chars().any(|c| c.is_control()) {
        return Err(FORMAT);
    }
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        if c == '\\' || c == '"' {
            out.push('\\');
        }
        out.push(c);
    }
    Ok(out)
}

fn split_args(plain: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    for c in plain.chars() {
        if c == '"' {
            in_quotes = !in_quotes;
            current.push(c);
        } else if c.is_ascii_whitespace() && !in_quotes {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn unquote(token: &str) -> &str {
    token
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(token)
}

fn is_launch_flag(token: &str) -> bool {
    unquote(token).eq_ignore_ascii_case(LAUNCH_FLAG)
}

fn is_command_token(token: &str) -> bool {
    unquote(token).eq_ignore_ascii_case("%command%")
}

fn same_exe(token: &str, exe: &Path) -> bool {
    let Some(target) = exe.to_str() else {
        return false;
    };
    let normalize = |s: &str| s.replace('/', "\\").to_ascii_lowercase();
    normalize(unquote(token)) == normalize(target)
}

fn apply_wrapper(raw: &str, op: &WrapperOp) -> Result<String, &'static str> {
    let plain = vdf_unescape(raw)?;
    let tokens = split_args(&plain);
    let mut kept = Vec::with_capacity(tokens.len());
    let mut i = 0;
    while i < tokens.len() {
        if i + 1 < tokens.len() && is_launch_flag(&tokens[i + 1]) {
            i += 2;
            continue;
        }
        if is_launch_flag(&tokens[i]) {
            i += 1;
            continue;
        }
        kept.push(tokens[i].clone());
        i += 1;
    }
    let result_tokens = match op {
        WrapperOp::Set(exe) => {
            let exe_str = exe.to_str().ok_or(FORMAT)?;
            if exe_str.is_empty() || exe_str.contains('"') || exe_str.chars().any(char::is_control)
            {
                return Err(FORMAT);
            }
            let quoted = format!("\"{exe_str}\"");
            let has_command = kept.iter().any(|t| is_command_token(t));
            let mut out = Vec::with_capacity(kept.len() + 3);
            out.push(quoted);
            out.push(LAUNCH_FLAG.to_owned());
            if !has_command {
                out.push("%command%".to_owned());
            }
            out.extend(kept);
            out
        }
        WrapperOp::Clear => {
            if kept.first().is_some_and(|t| is_command_token(t)) {
                kept.remove(0);
            }
            kept
        }
    };
    vdf_escape(&result_tokens.join(" "))
}

pub fn has_wrapper(input: &str, exe: &Path) -> Result<bool, &'static str> {
    let mut reader = Reader {
        text: input,
        pos: usize::from(input.starts_with('\u{feff}')) * 3,
        close: None,
        options: None,
    };
    reader.scan()?;
    let Some(range) = reader.options else {
        return Ok(false);
    };
    let plain = vdf_unescape(&input[range])?;
    let tokens = split_args(&plain);
    for idx in 0..tokens.len().saturating_sub(1) {
        if same_exe(&tokens[idx], exe) && is_launch_flag(&tokens[idx + 1]) {
            return Ok(tokens[idx + 2..].iter().any(|t| is_command_token(t)));
        }
    }
    Ok(false)
}

pub fn is_wrapper_installed(path: &Path, exe: &Path) -> io::Result<bool> {
    let current = read_bounded(path, LIMIT)?;
    has_wrapper(&current, exe).map_err(io::Error::other)
}

pub fn update_options(input: &str, options: &SteamOptions) -> Result<String, &'static str> {
    if options.wrapper.is_none() {
        if let Some(link) = &options.home {
            return update(input, link);
        }
        let mut reader = Reader {
            text: input,
            pos: usize::from(input.starts_with('\u{feff}')) * 3,
            close: None,
            options: None,
        };
        reader.scan()?;
        return Ok(input.to_owned());
    }
    let mut reader = Reader {
        text: input,
        pos: usize::from(input.starts_with('\u{feff}')) * 3,
        close: None,
        options: None,
    };
    let close = reader.scan()?;
    let current_raw = reader.options.clone().map_or("", |r| &input[r]);
    let mut next_raw = match &options.wrapper {
        Some(op) => apply_wrapper(current_raw, op)?,
        None => current_raw.to_owned(),
    };
    if let Some(link) = &options.home {
        next_raw = replace_link(&next_raw, &link.url());
    }
    let mut result = input.to_owned();
    if let Some(range) = reader.options {
        result.replace_range(range, &next_raw);
    } else if !next_raw.is_empty() {
        let line_start = input[..close].rfind('\n').map_or(0, |p| p + 1);
        let indent = &input[line_start..close];
        let newline = if input.contains("\r\n") { "\r\n" } else { "\n" };
        if indent.trim().is_empty() {
            result.insert_str(
                line_start,
                &format!("{indent}\t\"LaunchOptions\"\t\t\"{next_raw}\"{newline}"),
            );
        } else {
            result.insert_str(close, &format!(" \"LaunchOptions\" \"{next_raw}\" "));
        }
    }
    Ok(result)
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

pub fn needs_options_change(path: &Path, options: &SteamOptions) -> io::Result<bool> {
    let current = read_bounded(path, LIMIT)?;
    Ok(update_options(&current, options).map_err(io::Error::other)? != current)
}

pub fn apply(path: &Path, link: &Launch) -> io::Result<bool> {
    apply_options(
        path,
        &SteamOptions {
            home: Some(link.clone()),
            wrapper: None,
        },
    )
}

pub fn apply_options(path: &Path, options: &SteamOptions) -> io::Result<bool> {
    let current = read_bounded(path, LIMIT)?;
    let updated = update_options(&current, options).map_err(io::Error::other)?;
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
