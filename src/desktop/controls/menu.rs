#[path = "menu_fallback.rs"]
mod fallback;

use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File},
    io::{Cursor, Read},
    path::Path,
    time::SystemTime,
};
use vrctogether::{
    config::is_unsafe_text_char,
    links::{AvatarId, UserId},
    osc::{self, ParamValue, Snapshot, valid_toggle},
};

const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_DEPTH: usize = 16;
const MAX_ITEMS: usize = 1024;
const MAX_ICONS: usize = 512;
const MAX_ICON_B64: usize = 96 * 1024;
const MAX_ICON_DIM: u32 = 128;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(super) enum ControlKind {
    SubMenu,
    Toggle,
    Button,
    Radial,
    TwoAxis,
    FourAxis,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ParamSlot {
    pub name: String,
    pub value: ParamValue,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MenuLabel {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<u16>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct MenuItem {
    pub name: String,
    pub kind: ControlKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sub_params: Vec<u16>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<MenuLabel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<MenuItem>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ExpressionMenu {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub params: Vec<ParamSlot>,
    pub items: Vec<MenuItem>,
}

pub(super) struct LoadedMenu {
    pub menu: ExpressionMenu,
    pub icons: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawLabel {
    #[serde(default)]
    name: String,
    #[serde(default)]
    icon: Option<u16>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RawItem {
    name: String,
    kind: ControlKind,
    #[serde(default)]
    icon: Option<u16>,
    #[serde(default)]
    param: Option<String>,
    #[serde(default)]
    value: Option<f32>,
    #[serde(default)]
    sub_params: Vec<String>,
    #[serde(default)]
    labels: Vec<RawLabel>,
    #[serde(default)]
    items: Vec<RawItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MenuFile {
    version: u32,
    avatar: AvatarId,
    #[serde(default)]
    name: String,
    #[serde(default)]
    icons: Vec<String>,
    root: Vec<RawItem>,
}

fn clean_label(input: &str) -> String {
    let mut out = String::new();
    for ch in input.trim().chars().filter(|c| !is_unsafe_text_char(*c)) {
        if out.len() + ch.len_utf8() > 120 {
            break;
        }
        out.push(ch);
    }
    out
}

fn strip_vf_prefix(name: &str) -> Option<&str> {
    let rest = name.strip_prefix("VF")?;
    if let Some(after) = rest.strip_prefix('_') {
        let (token, tail) = after.split_once('_')?;
        return (!token.is_empty()
            && token.len() <= 16
            && token.bytes().all(|b| b.is_ascii_alphanumeric())
            && !tail.is_empty())
        .then_some(tail);
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    (digits > 0 && rest.as_bytes().get(digits) == Some(&b'_') && digits + 1 < rest.len())
        .then_some(&rest[digits + 1..])
}

pub(super) fn valid_icon(data: &str) -> bool {
    if data.is_empty() {
        return true;
    }
    if data.len() > MAX_ICON_B64 {
        return false;
    }
    let Ok(bytes) = STANDARD.decode(data) else {
        return false;
    };
    let Ok(reader) = ImageReader::new(Cursor::new(&bytes)).with_guessed_format() else {
        return false;
    };
    if !matches!(
        reader.format(),
        Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
    ) {
        return false;
    }
    reader
        .into_dimensions()
        .is_ok_and(|(w, h)| (1..=MAX_ICON_DIM).contains(&w) && (1..=MAX_ICON_DIM).contains(&h))
}

impl ExpressionMenu {
    pub fn valid(&self) -> bool {
        if self.name.len() > 200
            || self.name.chars().any(is_unsafe_text_char)
            || self.params.len() > 8192
        {
            return false;
        }
        let mut seen = HashSet::new();
        for slot in &self.params {
            if !valid_toggle(&slot.name) || !slot.value.is_valid() || !seen.insert(&slot.name) {
                return false;
            }
        }
        let mut total = 0usize;
        valid_items(&self.items, self.params.len(), 0, &mut total)
    }
}

fn valid_items(items: &[MenuItem], param_count: usize, depth: usize, total: &mut usize) -> bool {
    if depth > MAX_DEPTH {
        return false;
    }
    for item in items {
        *total += 1;
        if *total > MAX_ITEMS
            || item.name.trim().is_empty()
            || item.name.len() > 200
            || item.name.chars().any(is_unsafe_text_char)
            || item.icon.is_some_and(|i| usize::from(i) >= MAX_ICONS)
            || item.param.is_some_and(|p| usize::from(p) >= param_count)
            || item.value.is_some_and(|v| !v.is_finite())
            || item.sub_params.len() > 4
            || item
                .sub_params
                .iter()
                .any(|p| usize::from(*p) >= param_count)
            || item.labels.len() > 4
            || item.labels.iter().any(|l| {
                l.name.len() > 120
                    || l.name.chars().any(is_unsafe_text_char)
                    || l.icon.is_some_and(|i| usize::from(i) >= MAX_ICONS)
            })
        {
            return false;
        }
        if !valid_items(&item.items, param_count, depth + 1, total) {
            return false;
        }
    }
    true
}

struct Binder<'snap> {
    snapshot: &'snap Snapshot,
    allowed: Option<&'snap HashSet<String>>,
    vf_by_suffix: HashMap<String, Option<String>>,
    index: HashMap<String, u16>,
    params: Vec<ParamSlot>,
    icon_count: usize,
    total: usize,
}

impl<'snap> Binder<'snap> {
    fn new(
        snapshot: &'snap Snapshot,
        allowed: Option<&'snap HashSet<String>>,
        icon_count: usize,
    ) -> Self {
        let mut vf_by_suffix: HashMap<String, Option<String>> = HashMap::new();
        for key in snapshot.params.keys() {
            if let Some(tail) = strip_vf_prefix(key) {
                vf_by_suffix
                    .entry(tail.to_owned())
                    .and_modify(|entry| *entry = None)
                    .or_insert_with(|| Some(key.clone()));
            }
        }
        Self {
            snapshot,
            allowed,
            vf_by_suffix,
            index: HashMap::new(),
            params: Vec::new(),
            icon_count,
            total: 0,
        }
    }

    fn resolve_param(&self, raw: &str) -> Option<String> {
        let raw = raw.trim();
        if raw.is_empty() {
            return None;
        }
        if self.snapshot.params.contains_key(raw) {
            return Some(raw.to_owned());
        }
        let sanitized = osc::sanitize_param_name(raw);
        if self.snapshot.params.contains_key(&sanitized) {
            return Some(sanitized);
        }
        if let Some(tail) = strip_vf_prefix(&sanitized) {
            if self.snapshot.params.contains_key(tail) {
                return Some(tail.to_owned());
            }
            if let Some(Some(live)) = self.vf_by_suffix.get(tail) {
                return Some(live.clone());
            }
        } else if let Some(Some(live)) = self.vf_by_suffix.get(&sanitized) {
            return Some(live.clone());
        }
        None
    }

    fn bind_param(&mut self, name: Option<&str>) -> Option<u16> {
        let resolved = self.resolve_param(name?)?;
        if !valid_toggle(&resolved) {
            return None;
        }
        if let Some(allowed) = self.allowed
            && !allowed.contains(&resolved)
        {
            return None;
        }
        let value = *self.snapshot.params.get(&resolved)?;
        if let Some(&slot) = self.index.get(&resolved) {
            return Some(slot);
        }
        let slot = u16::try_from(self.params.len()).ok()?;
        self.params.push(ParamSlot {
            name: resolved.clone(),
            value,
        });
        self.index.insert(resolved, slot);
        Some(slot)
    }

    fn bind_icon(&self, icon: Option<u16>) -> Option<u16> {
        icon.filter(|&i| usize::from(i) < self.icon_count && usize::from(i) < MAX_ICONS)
    }

    fn convert(&mut self, raw: &[RawItem], depth: usize) -> Vec<MenuItem> {
        if depth > MAX_DEPTH {
            return Vec::new();
        }
        let mut out = Vec::new();
        for item in raw {
            if self.total >= MAX_ITEMS {
                break;
            }
            let name = clean_label(&item.name);
            if name.is_empty() {
                continue;
            }
            let param = self.bind_param(item.param.as_deref());
            let value = item.value.filter(|v| v.is_finite());
            let icon = self.bind_icon(item.icon);
            match item.kind {
                ControlKind::SubMenu => {
                    self.total += 1;
                    let items = self.convert(&item.items, depth + 1);
                    if items.is_empty() && param.is_none() {
                        self.total -= 1;
                        continue;
                    }
                    out.push(MenuItem {
                        name,
                        kind: ControlKind::SubMenu,
                        icon,
                        param,
                        value,
                        sub_params: Vec::new(),
                        labels: Vec::new(),
                        items,
                    });
                }
                ControlKind::Toggle | ControlKind::Button => {
                    let Some(slot) = param else {
                        continue;
                    };
                    self.total += 1;
                    out.push(MenuItem {
                        name,
                        kind: item.kind,
                        icon,
                        param: Some(slot),
                        value: Some(value.unwrap_or(1.0)),
                        sub_params: Vec::new(),
                        labels: Vec::new(),
                        items: Vec::new(),
                    });
                }
                ControlKind::Radial => {
                    let sub = item
                        .sub_params
                        .first()
                        .and_then(|s| self.bind_param(Some(s.as_str())));
                    let Some(sub_slot) = sub else {
                        continue;
                    };
                    self.total += 1;
                    out.push(MenuItem {
                        name,
                        kind: ControlKind::Radial,
                        icon,
                        param,
                        value,
                        sub_params: vec![sub_slot],
                        labels: Vec::new(),
                        items: Vec::new(),
                    });
                }
                ControlKind::TwoAxis | ControlKind::FourAxis => {
                    let want = if item.kind == ControlKind::TwoAxis {
                        2
                    } else {
                        4
                    };
                    let mut sub_params = Vec::with_capacity(want);
                    for s in item.sub_params.iter().take(want) {
                        if let Some(slot) = self.bind_param(Some(s.as_str())) {
                            sub_params.push(slot);
                        }
                    }
                    if sub_params.is_empty() {
                        continue;
                    }
                    let labels = item
                        .labels
                        .iter()
                        .take(4)
                        .map(|l| MenuLabel {
                            name: clean_label(&l.name),
                            icon: self.bind_icon(l.icon),
                        })
                        .collect();
                    self.total += 1;
                    out.push(MenuItem {
                        name,
                        kind: item.kind,
                        icon,
                        param,
                        value,
                        sub_params,
                        labels,
                        items: Vec::new(),
                    });
                }
            }
        }
        out
    }
}

fn try_load_file(
    menus_dir: &Path,
    snapshot: &Snapshot,
    allowed: Option<&HashSet<String>>,
) -> Option<LoadedMenu> {
    let path = menus_dir.join(format!("{}.json", snapshot.id.as_str()));
    let file = File::open(path).ok()?;
    let mut raw = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut raw).ok()?;
    if raw.len() > usize::try_from(MAX_FILE).ok()? {
        return None;
    }
    let parsed: MenuFile = serde_json::from_slice(&raw).ok()?;
    if parsed.version != 1 || parsed.avatar != snapshot.id {
        return None;
    }
    let icons: Vec<String> = parsed.icons.into_iter().take(MAX_ICONS).collect();
    let mut binder = Binder::new(snapshot, allowed, icons.len());
    let items = binder.convert(&parsed.root, 0);
    let menu = ExpressionMenu {
        name: clean_label(&parsed.name),
        params: binder.params,
        items,
    };
    menu.valid().then_some(LoadedMenu { menu, icons })
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct FileStamp {
    menu: Option<(SystemTime, u64)>,
    local: Option<(SystemTime, u64)>,
}

fn stat_file(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

pub(super) fn file_stamp(
    menus_dir: &Path,
    log_dir: &Path,
    user: Option<&UserId>,
    avatar: &AvatarId,
) -> FileStamp {
    let menu_path = menus_dir.join(format!("{}.json", avatar.as_str()));
    let local_path = user.map(|uid| {
        log_dir
            .join("LocalAvatarData")
            .join(uid.as_str())
            .join(avatar.as_str())
    });
    FileStamp {
        menu: stat_file(&menu_path),
        local: local_path.as_deref().and_then(stat_file),
    }
}

pub(super) fn load_for_avatar(
    menus_dir: &Path,
    log_dir: &Path,
    user: Option<&UserId>,
    snapshot: &Snapshot,
    selected: &[String],
    all_toggles: bool,
) -> LoadedMenu {
    let allowed = (!all_toggles).then(|| selected.iter().cloned().collect::<HashSet<_>>());
    if let Some(loaded) = try_load_file(menus_dir, snapshot, allowed.as_ref()) {
        return loaded;
    }
    if !all_toggles {
        return LoadedMenu {
            menu: ExpressionMenu {
                name: String::new(),
                params: Vec::new(),
                items: Vec::new(),
            },
            icons: Vec::new(),
        };
    }
    fallback::build(log_dir, user, snapshot)
}
