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
pub enum HomeOp {
    Set(Launch),
    Clear,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WrapperOp {
    Set(PathBuf),
    Clear,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InstalledOptions {
    pub wrapper: bool,
    pub home_link: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SteamOptions {
    pub home: Option<HomeOp>,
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

struct RawToken {
    range: Range<usize>,
    plain: String,
    ends_with_bare_backslash: bool,
}

#[derive(Default)]
struct TokenScan {
    tokens: Vec<RawToken>,
    start: Option<usize>,
    plain: String,
    inside: bool,
    bare_backslash: bool,
}

impl TokenScan {
    fn flush(&mut self, end: usize) {
        if let Some(left) = self.start.take() {
            self.tokens.push(RawToken {
                range: left..end,
                plain: std::mem::take(&mut self.plain),
                ends_with_bare_backslash: std::mem::take(&mut self.bare_backslash),
            });
        }
    }
}

fn scan_raw_tokens(options: &str) -> Result<Vec<RawToken>, &'static str> {
    let mut scan = TokenScan::default();
    let mut pos = 0;
    while pos < options.len() {
        let c = options[pos..].chars().next().ok_or(FORMAT)?;
        if c == '\\' {
            let next = options[pos + 1..].chars().next().ok_or(FORMAT)?;
            match next {
                '\\' | '"' => {
                    scan.start.get_or_insert(pos);
                    if next == '"' {
                        scan.inside = !scan.inside;
                    }
                    scan.plain.push(next);
                    scan.bare_backslash = false;
                    pos += 2;
                }
                'n' | 't' => {
                    if scan.inside {
                        scan.start.get_or_insert(pos);
                        scan.plain.push(if next == 'n' { '\n' } else { '\t' });
                        scan.bare_backslash = false;
                    } else {
                        scan.flush(pos);
                    }
                    pos += 2;
                }
                other if other.is_ascii_whitespace() => {
                    scan.start.get_or_insert(pos);
                    scan.plain.push('\\');
                    scan.bare_backslash = true;
                    pos += 1;
                }
                other => {
                    scan.start.get_or_insert(pos);
                    scan.plain.push('\\');
                    scan.plain.push(other);
                    scan.bare_backslash = false;
                    pos += 1 + other.len_utf8();
                }
            }
            continue;
        }
        if c.is_ascii_whitespace() && !scan.inside {
            scan.flush(pos);
        } else {
            scan.start.get_or_insert(pos);
            if c == '"' {
                scan.inside = !scan.inside;
            }
            scan.plain.push(c);
            scan.bare_backslash = false;
        }
        pos += c.len_utf8();
    }
    scan.flush(options.len());
    Ok(scan.tokens)
}

fn is_vrchat_link_plain(token: &str) -> bool {
    unquote(token)
        .get(..9)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("vrchat://"))
}

fn apply_home(options: &str, op: &HomeOp) -> Result<String, &'static str> {
    let tokens = scan_raw_tokens(options)?;
    let mut is_link = Vec::with_capacity(tokens.len());
    let mut has_link = false;
    let mut command_end = None;
    for token in &tokens {
        let link = is_vrchat_link_plain(&token.plain);
        if link {
            has_link = true;
        } else if is_command_token(&token.plain) {
            command_end = Some(token.range.end);
        }
        is_link.push(link);
    }
    match op {
        HomeOp::Clear => {
            if !has_link {
                return Ok(options.to_owned());
            }
            let mut out = String::with_capacity(options.len() + 1);
            let mut prev_end: Option<usize> = None;
            let mut skipped_since_prev = false;
            let mut last_bare_backslash = false;
            for (token, link) in tokens.iter().zip(is_link) {
                if link {
                    skipped_since_prev = true;
                    continue;
                }
                if let Some(prev) = prev_end {
                    if skipped_since_prev {
                        out.push(' ');
                    } else {
                        out.push_str(&options[prev..token.range.start]);
                    }
                }
                out.push_str(&options[token.range.clone()]);
                prev_end = Some(token.range.end);
                skipped_since_prev = false;
                last_bare_backslash = token.ends_with_bare_backslash;
            }
            if last_bare_backslash {
                out.push('\\');
            }
            Ok(out)
        }
        HomeOp::Set(launch) => {
            let url = launch.url();
            if has_link {
                let mut out = String::with_capacity(options.len() + url.len() + 1);
                let mut prev_end: Option<usize> = None;
                let mut replaced = false;
                let mut skipped_since_prev = false;
                let mut last_bare_backslash = false;
                for (token, link) in tokens.iter().zip(is_link) {
                    if link && replaced {
                        skipped_since_prev = true;
                        continue;
                    }
                    if let Some(prev) = prev_end {
                        if skipped_since_prev {
                            out.push(' ');
                        } else {
                            out.push_str(&options[prev..token.range.start]);
                        }
                    } else {
                        out.push_str(&options[..token.range.start]);
                    }
                    if link {
                        let raw = &options[token.range.clone()];
                        let quoted = raw.starts_with("\\\"") && raw.ends_with("\\\"");
                        if quoted {
                            out.push_str("\\\"");
                            out.push_str(&url);
                            out.push_str("\\\"");
                        } else {
                            out.push_str(&url);
                        }
                        replaced = true;
                        last_bare_backslash = false;
                    } else {
                        out.push_str(&options[token.range.clone()]);
                        last_bare_backslash = token.ends_with_bare_backslash;
                    }
                    prev_end = Some(token.range.end);
                    skipped_since_prev = false;
                }
                if let Some(prev) = prev_end
                    && !skipped_since_prev
                {
                    out.push_str(&options[prev..]);
                } else if last_bare_backslash {
                    out.push('\\');
                }
                return Ok(out);
            }
            if let Some(pos) = command_end {
                let mut out = String::with_capacity(options.len() + url.len() + 1);
                out.push_str(&options[..pos]);
                out.push(' ');
                out.push_str(&url);
                out.push_str(&options[pos..]);
                Ok(out)
            } else if let (Some(first), Some(last)) = (tokens.first(), tokens.last()) {
                let mut out = String::with_capacity(options.len() + url.len() + 2);
                out.push_str(&url);
                out.push(' ');
                out.push_str(&options[first.range.start..last.range.end]);
                if last.ends_with_bare_backslash {
                    out.push('\\');
                }
                Ok(out)
            } else {
                Ok(url)
            }
        }
    }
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
    let tokens: Vec<String> = scan_raw_tokens(raw)?.into_iter().map(|t| t.plain).collect();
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

fn launch_tokens(input: &str) -> Result<Vec<String>, &'static str> {
    let mut reader = Reader {
        text: input,
        pos: usize::from(input.starts_with('\u{feff}')) * 3,
        close: None,
        options: None,
    };
    reader.scan()?;
    let Some(range) = reader.options else {
        return Ok(Vec::new());
    };
    Ok(scan_raw_tokens(&input[range])?
        .into_iter()
        .map(|t| t.plain)
        .collect())
}

fn tokens_have_wrapper(tokens: &[String], exe: &Path) -> bool {
    for idx in 0..tokens.len().saturating_sub(1) {
        if same_exe(&tokens[idx], exe) && is_launch_flag(&tokens[idx + 1]) {
            return tokens[idx + 2..].iter().any(|t| is_command_token(t));
        }
    }
    false
}

pub fn inspect_options(input: &str, exe: &Path) -> Result<InstalledOptions, &'static str> {
    let tokens = launch_tokens(input)?;
    Ok(InstalledOptions {
        wrapper: tokens_have_wrapper(&tokens, exe),
        home_link: tokens.iter().any(|t| is_vrchat_link_plain(t)),
    })
}

pub fn has_wrapper(input: &str, exe: &Path) -> Result<bool, &'static str> {
    Ok(tokens_have_wrapper(&launch_tokens(input)?, exe))
}

pub fn has_home_link(input: &str) -> Result<bool, &'static str> {
    Ok(launch_tokens(input)?
        .iter()
        .any(|t| is_vrchat_link_plain(t)))
}

pub fn inspect_installed(path: &Path, exe: &Path) -> io::Result<InstalledOptions> {
    let current = read_bounded(path, LIMIT)?;
    inspect_options(&current, exe).map_err(io::Error::other)
}

pub fn is_wrapper_installed(path: &Path, exe: &Path) -> io::Result<bool> {
    let current = read_bounded(path, LIMIT)?;
    has_wrapper(&current, exe).map_err(io::Error::other)
}

pub fn is_home_link_installed(path: &Path) -> io::Result<bool> {
    let current = read_bounded(path, LIMIT)?;
    has_home_link(&current).map_err(io::Error::other)
}

pub fn update_options(input: &str, options: &SteamOptions) -> Result<String, &'static str> {
    let mut reader = Reader {
        text: input,
        pos: usize::from(input.starts_with('\u{feff}')) * 3,
        close: None,
        options: None,
    };
    let close = reader.scan()?;
    if options.wrapper.is_none() && options.home.is_none() {
        return Ok(input.to_owned());
    }
    let current_raw = reader.options.clone().map_or("", |r| &input[r]);
    let mut next_raw = match &options.wrapper {
        Some(op) => apply_wrapper(current_raw, op)?,
        None => current_raw.to_owned(),
    };
    if let Some(op) = &options.home {
        next_raw = apply_home(&next_raw, op)?;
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
    update_options(
        input,
        &SteamOptions {
            home: Some(HomeOp::Set(link.clone())),
            wrapper: None,
        },
    )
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
            home: Some(HomeOp::Set(link.clone())),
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
