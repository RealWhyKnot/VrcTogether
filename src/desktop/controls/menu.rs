use base64::{Engine, engine::general_purpose::STANDARD};
use image::{ImageFormat, ImageReader};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::File,
    io::{Cursor, Read},
    path::Path,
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
    input
        .trim()
        .chars()
        .filter(|c| !is_unsafe_text_char(*c))
        .take(120)
        .collect()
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
    index: HashMap<String, u16>,
    params: Vec<ParamSlot>,
    icon_count: usize,
    total: usize,
}

impl<'snap> Binder<'snap> {
    fn bind_param(&mut self, name: Option<&str>) -> Option<u16> {
        let name = name?.trim();
        if name.is_empty() || !valid_toggle(name) {
            return None;
        }
        if let Some(allowed) = self.allowed
            && !allowed.contains(name)
        {
            return None;
        }
        let value = *self.snapshot.params.get(name)?;
        if let Some(&slot) = self.index.get(name) {
            return Some(slot);
        }
        let slot = u16::try_from(self.params.len()).ok()?;
        self.params.push(ParamSlot {
            name: name.to_owned(),
            value,
        });
        self.index.insert(name.to_owned(), slot);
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
                    let items = self.convert(&item.items, depth + 1);
                    if items.is_empty() && param.is_none() {
                        continue;
                    }
                    self.total += 1;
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
    let mut binder = Binder {
        snapshot,
        allowed,
        index: HashMap::new(),
        params: Vec::new(),
        icon_count: icons.len(),
        total: 0,
    };
    let items = binder.convert(&parsed.root, 0);
    let menu = ExpressionMenu {
        name: clean_label(&parsed.name),
        params: binder.params,
        items,
    };
    menu.valid().then_some(LoadedMenu { menu, icons })
}

#[derive(Default)]
struct FolderNode {
    folders: BTreeMap<String, FolderNode>,
    leaves: Vec<MenuItem>,
}

impl FolderNode {
    fn insert(&mut self, parts: &[&str], item: MenuItem) {
        if let Some((head, tail)) = parts.split_first()
            && !tail.is_empty()
        {
            self.folders
                .entry((*head).to_owned())
                .or_default()
                .insert(tail, item);
        } else {
            self.leaves.push(item);
        }
    }

    fn into_items(self, remaining: &mut usize) -> Vec<MenuItem> {
        let mut out = Vec::new();
        for (name, child) in self.folders {
            if *remaining == 0 {
                break;
            }
            *remaining -= 1;
            let items = child.into_items(remaining);
            if items.is_empty() {
                *remaining += 1;
            } else {
                out.push(MenuItem {
                    name,
                    kind: ControlKind::SubMenu,
                    icon: None,
                    param: None,
                    value: None,
                    sub_params: Vec::new(),
                    labels: Vec::new(),
                    items,
                });
            }
        }
        for leaf in self.leaves {
            if *remaining == 0 {
                break;
            }
            *remaining -= 1;
            out.push(leaf);
        }
        out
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
    let ordered_names: Vec<String> = if let Some(uid) = user
        && let Some(saved) = osc::local_avatar_params(log_dir, uid, &snapshot.id)
    {
        saved
            .into_iter()
            .filter(|name| snapshot.params.contains_key(name) && !osc::is_noise_param(name))
            .collect()
    } else {
        snapshot
            .params
            .keys()
            .filter(|name| !osc::is_noise_param(name))
            .cloned()
            .collect()
    };
    if ordered_names.len() > MAX_ITEMS {
        return LoadedMenu {
            menu: ExpressionMenu {
                name: String::new(),
                params: Vec::new(),
                items: Vec::new(),
            },
            icons: Vec::new(),
        };
    }

    let mut params = Vec::new();
    let mut seen = HashSet::new();
    let mut root = FolderNode::default();
    for name in ordered_names {
        if !seen.insert(name.clone()) {
            continue;
        }
        let Some(&value) = snapshot.params.get(&name) else {
            continue;
        };
        let Ok(slot) = u16::try_from(params.len()) else {
            break;
        };
        params.push(ParamSlot {
            name: name.clone(),
            value,
        });
        let parts: Vec<&str> = name.split('/').collect();
        let leaf_name = clean_label(parts.last().copied().unwrap_or(&name));
        if leaf_name.is_empty() {
            continue;
        }
        let item = match value {
            ParamValue::Bool(_) | ParamValue::Int(_) => MenuItem {
                name: leaf_name,
                kind: ControlKind::Toggle,
                icon: None,
                param: Some(slot),
                value: Some(1.0),
                sub_params: Vec::new(),
                labels: Vec::new(),
                items: Vec::new(),
            },
            ParamValue::Float(_) => MenuItem {
                name: leaf_name,
                kind: ControlKind::Radial,
                icon: None,
                param: None,
                value: None,
                sub_params: vec![slot],
                labels: Vec::new(),
                items: Vec::new(),
            },
        };
        root.insert(&parts, item);
    }

    let mut remaining = MAX_ITEMS;
    LoadedMenu {
        menu: ExpressionMenu {
            name: String::new(),
            params,
            items: root.into_items(&mut remaining),
        },
        icons: Vec::new(),
    }
}
