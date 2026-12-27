use super::{ControlKind, ExpressionMenu, LoadedMenu, MAX_ITEMS, MenuItem, ParamSlot, clean_label};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};
use vrctogether::{
    links::UserId,
    osc::{self, ParamValue, Snapshot},
};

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

pub(super) fn build(log_dir: &Path, user: Option<&UserId>, snapshot: &Snapshot) -> LoadedMenu {
    let mut ordered_names = Vec::new();
    let mut seen_names = HashSet::new();
    if let Some(uid) = user
        && let Some(saved) = osc::local_avatar_params(log_dir, uid, &snapshot.id)
    {
        for raw in saved {
            let resolved = if snapshot.params.contains_key(&raw) {
                raw
            } else {
                osc::sanitize_param_name(&raw)
            };
            if snapshot.params.contains_key(&resolved)
                && !osc::is_noise_param(&resolved)
                && seen_names.insert(resolved.clone())
            {
                ordered_names.push(resolved);
            }
        }
    }
    for name in snapshot.params.keys() {
        if !osc::is_noise_param(name) && seen_names.insert(name.clone()) {
            ordered_names.push(name.clone());
        }
    }
    if ordered_names.len() > MAX_ITEMS {
        ordered_names.truncate(MAX_ITEMS);
    }

    let mut params = Vec::new();
    let mut root = FolderNode::default();
    for name in ordered_names {
        let Some(&value) = snapshot.params.get(&name) else {
            continue;
        };
        let parts: Vec<&str> = name.split('/').collect();
        let leaf_name = clean_label(parts.last().copied().unwrap_or(&name));
        if leaf_name.is_empty() {
            continue;
        }
        let Ok(slot) = u16::try_from(params.len()) else {
            break;
        };
        params.push(ParamSlot {
            name: name.clone(),
            value,
        });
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
