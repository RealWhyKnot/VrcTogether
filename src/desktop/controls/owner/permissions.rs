use super::super::{
    menu,
    protocol::{Choice, Feedback, Menu},
    public::{self, Edit, Work},
    remember::{Access, WRONG_USER},
};
use super::{
    Account, Action, Channel, Event, INVALID, Interface, Link, OscAccess, Packet, Pending,
    PublicAccess, Publish, Result, Sharing, catalog, osc,
};
use std::{collections::HashSet, sync::Arc, time::Duration};
use vrctogether::{
    api::{Avatar, MAX_AVATARS},
    links::AvatarId,
};

const CHOOSE: &str = "Choose at least one control or avatar option to share.";

#[derive(Clone, Copy)]
struct GrantScope {
    all_toggles: bool,
    avatars: bool,
    public: PublicAccess,
    osc: OscAccess,
}

impl Sharing {
    pub(super) fn list_event(&self, ui: &Interface) -> Result<()> {
        ui.emit(Event::PublicList {
            items: self.public.items(),
            revision: self.revision,
        })
    }

    pub(super) async fn edit_public(
        &mut self,
        ui: &Interface,
        action: Action,
        channel: Option<&mut Channel>,
    ) -> Result<()> {
        let edit = match action {
            Action::AddPublic { value, revision } if revision == self.revision => {
                if let Err(message) = self.public.check_storage() {
                    return ui.error(message);
                }
                let Some(id) = AvatarId::from_input(&value) else {
                    return ui.error(public::BAD_LINK);
                };
                if let Err(error) = self.public.start(Work::Owner, id, &self.snapshot.id) {
                    return ui.error(public::message(error));
                }
                if channel.is_some() {
                    return Ok(());
                }
                match self.public.finish().await?.1 {
                    Ok(avatar) => Edit::Add(avatar),
                    Err(error) => return ui.error(public::message(error)),
                }
            }
            Action::RemovePublic { id, revision } if revision == self.revision => Edit::Remove(id),
            _ => return ui.error(osc::CHANGED),
        };
        self.apply_edit(ui, channel, edit, false).await
    }

    async fn apply_edit(
        &mut self,
        ui: &Interface,
        channel: Option<&mut Channel>,
        edit: Edit,
        friend: bool,
    ) -> Result<()> {
        let full = self.public.enabled()
            && matches!(edit, Edit::Add(_))
            && self
                .library
                .as_ref()
                .is_some_and(|lib| lib.avatars.len() >= MAX_AVATARS);
        let result = if full {
            Err(public::message(Feedback::ListFull).into())
        } else {
            self.public.edit(ui, edit).await
        };
        if let Err(message) = result {
            if friend && let Some(channel) = channel {
                return Self::reply(
                    ui,
                    channel,
                    if full {
                        Feedback::ListFull
                    } else {
                        Feedback::Unavailable
                    },
                )
                .await;
            }
            return ui.error(message);
        }
        if let Some(channel) = channel
            && self.public.enabled()
        {
            self.previews.clear();
            self.public.merge(&mut self.library)?;
            return self.publish(ui, channel, Publish::Edited { friend }).await;
        }
        self.list_event(ui)
    }

    pub(super) async fn checked(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        work: Work,
        result: std::result::Result<Avatar, Feedback>,
    ) -> Result<()> {
        let avatar = match result {
            Ok(avatar) => avatar,
            Err(error) if work == Work::Owner => return ui.error(public::message(error)),
            Err(error) => return Self::reply(ui, channel, error).await,
        };
        if !matches!(work, Work::Wear | Work::WearFavorite) {
            return self
                .apply_edit(ui, Some(channel), Edit::Add(avatar), work == Work::Friend)
                .await;
        }
        self.device.check(&self.snapshot.id).await?;
        if !ui.actions.is_empty() {
            return Self::reply(ui, channel, Feedback::Wait).await;
        }
        let select_res = if work == Work::WearFavorite {
            let allowed = self.owned_enabled
                && self
                    .library
                    .as_ref()
                    .is_some_and(|l| l.avatars.iter().any(|a| a.id == avatar.id && a.favorite));
            if !allowed {
                Err(Feedback::Denied)
            } else {
                self.public.select_favorite(ui, &avatar.id).await
            }
        } else {
            self.public.select(ui, &avatar).await
        };
        if let Err(error) = select_res {
            return Self::reply(ui, channel, error).await;
        }
        self.wearing(ui, channel, avatar.id).await
    }

    pub(super) fn owned(&self) -> bool {
        self.owned_enabled || self.has_owned_library()
    }

    pub(super) fn has_owned_library(&self) -> bool {
        self.library
            .as_ref()
            .is_some_and(|lib| lib.avatars.iter().any(|item| !item.public))
    }

    fn choose(
        &self,
        ui: &Interface,
        live: bool,
        avatars: bool,
        public: PublicAccess,
        osc: OscAccess,
    ) -> Result<()> {
        ui.emit(Event::Choose {
            avatar: self.snapshot.id.clone(),
            toggles: self
                .snapshot
                .toggles
                .iter()
                .map(|(key, v)| (key.clone(), *v))
                .collect(),
            selected: self.selected.clone(),
            all_toggles: self.all_toggles,
            avatars,
            public,
            osc,
            items: self.public.items(),
            live,
            revision: self.revision,
        })
    }

    fn validate_selection(
        &self,
        names: Vec<String>,
        revision: u32,
        scope: GrantScope,
    ) -> Result<Vec<String>> {
        if revision != self.revision
            || (!scope.all_toggles && names.len() > self.snapshot.toggles.len())
        {
            return Err(osc::CHANGED.into());
        }
        let selected = if scope.all_toggles {
            self.snapshot.toggles.keys().cloned().collect()
        } else {
            let mut seen = HashSet::new();
            if !names
                .iter()
                .all(|name| self.snapshot.toggles.contains_key(name) && seen.insert(name))
            {
                return Err(osc::CHANGED.into());
            }
            names
        };
        self.public.validate(scope.public)?;
        if selected.is_empty()
            && !scope.avatars
            && !self.public.has_controls(scope.public)
            && !scope.osc.any()
            && !self.remembered
        {
            return Err(CHOOSE.into());
        }
        Ok(selected)
    }

    fn commit_selection(&mut self, selected: Vec<String>, scope: GrantScope) {
        self.all_toggles = scope.all_toggles;
        self.selected = selected;
        self.osc = scope.osc;
        self.extras.release_for_revoked(&self.device, self.osc);
    }

    fn select(&mut self, names: Vec<String>, revision: u32, scope: GrantScope) -> Result<()> {
        let selected = self.validate_selection(names, revision, scope)?;
        self.commit_selection(selected, scope);
        Ok(())
    }

    pub(super) async fn prepare(
        &mut self,
        ui: &mut Interface,
        account: Option<&Account>,
    ) -> Result<()> {
        self.choose(ui, false, self.owned(), self.public.access, self.osc)?;
        let mut poll = tokio::time::interval(Duration::from_secs(2));
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        poll.tick().await;
        loop {
            let action = tokio::select! {
                action = ui.actions.recv() => action,
                _ = poll.tick() => {
                    if let Ok(next) = self.device.snapshot().await {
                        let switched = next.id != self.snapshot.id;
                        if switched || !next.toggles.keys().eq(self.snapshot.toggles.keys()) {
                            self.reconcile_selection(ui, &next, switched);
                            self.snapshot = next;
                            self.revision += 1;
                            self.choose(ui, false, self.owned(), self.public.access, self.osc)?;
                        }
                    }
                    if !self.public.busy() && self.public.reload_if_changed(ui).await? {
                        self.list_event(ui)?;
                    }
                    continue;
                }
            };
            if let Some(edit @ (Action::AddPublic { .. } | Action::RemovePublic { .. })) = action {
                self.edit_public(ui, edit, None).await?;
                continue;
            }
            if let Some(Action::Scan {
                selection,
                all_toggles,
                avatars,
                public,
                osc,
                revision,
            }) = action
            {
                if self.remembered
                    || revision != self.revision
                    || (!all_toggles && selection.len() > self.snapshot.toggles.len())
                {
                    ui.error(osc::CHANGED)?;
                    continue;
                }
                let next = self.device.snapshot().await?;
                self.all_toggles = all_toggles;
                self.osc = osc;
                self.selected = if all_toggles {
                    next.toggles.keys().cloned().collect()
                } else {
                    selection
                        .into_iter()
                        .filter(|key| {
                            next.id == self.snapshot.id
                                && next.toggles.contains_key(key)
                                && self.snapshot.toggles.contains_key(key)
                        })
                        .collect()
                };
                self.snapshot = next;
                self.revision += 1;
                self.choose(
                    ui,
                    false,
                    avatars && (account.is_some() || self.owned()),
                    public,
                    osc,
                )?;
                continue;
            }
            let Some(Action::Share {
                selection,
                all_toggles,
                avatars,
                public,
                osc,
                revision,
            }) = action
            else {
                return Err(INVALID.into());
            };
            if let Err(message) = self.select(
                selection,
                revision,
                GrantScope {
                    all_toggles,
                    avatars,
                    public,
                    osc,
                },
            ) {
                ui.error(message)?;
                continue;
            }
            self.device.check(&self.snapshot.id).await?;
            if !avatars {
                self.owned_enabled = false;
                self.library = None;
            } else if !self.has_owned_library() && (account.is_some() || !self.owned_enabled) {
                if !self.remembered {
                    ui.emit(Event::Loading { library: true })?;
                }
                let library = match catalog::load(account, &self.snapshot.id).await {
                    Ok(library) if !library.avatars.is_empty() => library,
                    result => {
                        self.choose(ui, false, false, public, osc)?;
                        ui.error(result.err().unwrap_or_else(|| catalog::EMPTY.into()))?;
                        continue;
                    }
                };
                self.owned_enabled = true;
                self.library = Some(Arc::new(library));
                self.device.check(&self.snapshot.id).await?;
            } else {
                self.owned_enabled = true;
            }
            self.public.access = public;
            self.public.merge(&mut self.library)?;
            return Ok(());
        }
    }

    fn values(&self) -> Result<Vec<(String, bool)>> {
        self.selected
            .iter()
            .map(|name| {
                self.snapshot
                    .toggles
                    .get(name)
                    .map(|value| (name.clone(), *value))
                    .ok_or_else(|| osc::CHANGED.into())
            })
            .collect()
    }

    pub(super) async fn save(&self, ui: &Interface, first: bool) -> Result<Arc<Link>> {
        let mut link = if first {
            let mut secret = [0; 32];
            getrandom::fill(&mut secret).map_err(|_| INVALID)?;
            Link::new(
                ui.label.clone(),
                secret,
                Some(Access::new(ui.user.clone().ok_or(WRONG_USER)?)),
            )
        } else {
            ui.link_id
                .as_deref()
                .map_or_else(|| ui.store.link(), |id| ui.store.get(id))?
                .ok_or(INVALID)?
                .as_ref()
                .clone()
        };
        link.check(ui.user.as_ref())?;
        let access = link.access.as_mut().ok_or(INVALID)?;
        access.public = self.public.access;
        access.all_toggles = self.all_toggles;
        access.owned = self.owned_enabled;
        access.osc = self.osc;
        access.update(&self.snapshot.id, &self.selected, self.library.as_deref());
        ui.store.upsert(link, &ui.permission).await
    }

    pub(super) async fn publish(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        update: Publish,
    ) -> Result<()> {
        let toggles = self.values()?;
        let current = self.library.as_ref().and_then(|library| {
            library
                .avatars
                .iter()
                .position(|avatar| avatar.id == self.snapshot.id)
                .and_then(|slot| u16::try_from(slot).ok())
        });
        self.menu_stamp = menu::file_stamp(
            &ui.store.menus_dir(),
            &ui.log_dir,
            ui.user.as_ref(),
            &self.snapshot.id,
        );
        let loaded = menu::load_for_avatar(
            &ui.store.menus_dir(),
            &ui.log_dir,
            ui.user.as_ref(),
            &self.snapshot,
            &self.selected,
            self.all_toggles,
        );
        self.menu_params = loaded.menu.params.iter().map(|p| p.name.clone()).collect();
        self.menu_icons = loaded.icons;
        let expression_menu = (!loaded.menu.items.is_empty()).then_some(loaded.menu);
        getrandom::fill(&mut self.grant).map_err(|_| INVALID)?;
        let camera = if self.osc.camera {
            self.device.camera_snapshot().await
        } else {
            None
        };
        let height = self.effective_height();
        let packet = if (self.library.is_some() || self.public.can_add())
            && matches!(update, Publish::Refresh)
        {
            Packet::Selection {
                grant: self.grant,
                toggles,
                current,
                expression_menu,
            }
        } else {
            let mut menu = Menu {
                toggles,
                avatars: vec![],
                current,
                can_add: self.public.can_add(),
                added: matches!(update, Publish::Edited { friend: true }),
                avatars_pending: self.owned_enabled && !self.has_owned_library(),
                expression_menu,
                osc: self.osc,
                height,
                camera: camera.clone(),
            };
            if let Some(library) = &self.library {
                menu.avatars = library
                    .avatars
                    .iter()
                    .map(|avatar| Choice {
                        name: avatar.name.clone(),
                        purchased: avatar.purchased,
                        preview: avatar.has_image(),
                        public: avatar.public,
                        favorite: avatar.favorite,
                    })
                    .collect();
            }
            if !menu.valid() {
                return Err(INVALID.into());
            }
            if !self.remembered && !menu.has_controls() {
                return Err(match update {
                    Publish::Edited { .. } => "You removed the last shared avatar. Sharing ended.",
                    _ => "No controls left to share. Sharing ended.",
                }
                .into());
            }
            Packet::Access {
                grant: self.grant,
                menu,
            }
        };
        self.extras.last_height = height;
        self.extras.last_camera = camera;
        self.public.cancel();
        self.previews.cancel();
        self.floats.clear();
        self.preset_queue.clear();
        if matches!(self.pending, Some(Pending::Toggle(..) | Pending::Param(..))) {
            self.pending = None;
        }
        if self.baseline_avatar.as_ref() != Some(&self.snapshot.id) {
            self.baseline_avatar = Some(self.snapshot.id.clone());
            self.reset_baseline();
        }
        self.revision += 1;
        if matches!(update, Publish::Edited { .. } | Publish::Catalog) {
            self.list_event(ui)?;
        } else {
            self.choose(ui, true, self.owned(), self.public.access, self.osc)?;
        }
        let sent_selection = matches!(packet, Packet::Selection { .. });
        packet.send(channel).await?;
        if sent_selection && let Some(h) = height {
            ui.emit(Event::Height { height: h })?;
            Packet::Height { height: h }.send(channel).await?;
        }
        self.publish_looks(ui, Some(channel)).await
    }

    pub(super) async fn update(
        &mut self,
        ui: &Interface,
        channel: &mut Channel,
        account: Option<&Account>,
        action: Action,
    ) -> Result<()> {
        if matches!(
            action,
            Action::AddPublic { .. } | Action::RemovePublic { .. }
        ) {
            return self.edit_public(ui, action, Some(channel)).await;
        }
        let Some(action) = self.handle_look_or_sync(ui, channel, action).await? else {
            return Ok(());
        };
        let Action::Share {
            selection,
            all_toggles,
            avatars,
            public,
            osc,
            revision,
        } = action
        else {
            return Err(INVALID.into());
        };
        let scope = GrantScope {
            all_toggles,
            avatars,
            public,
            osc,
        };
        let selected = match self.validate_selection(selection, revision, scope) {
            Ok(selected) => selected,
            Err(message) => return ui.error(message),
        };
        let added = if avatars
            && !self.has_owned_library()
            && (account.is_some() || !self.owned_enabled)
        {
            self.extras.release_for_revoked(&self.device, osc);
            match self.load_connected_library(ui, channel, account).await? {
                Ok(library) if !library.avatars.is_empty() => Some(Arc::new(library)),
                result => return ui.error(result.err().unwrap_or_else(|| catalog::EMPTY.into())),
            }
        } else {
            None
        };
        let osc_changed = osc != self.osc;
        self.commit_selection(selected, scope);
        let fresh = avatars != self.owned()
            || public != self.public.access
            || osc_changed
            || added.is_some();
        if fresh {
            self.auto_refresh.reset(tokio::time::Instant::now());
            self.previews.clear();
            self.owned_enabled = avatars;
            if !avatars || added.is_some() {
                self.library = added;
            }
            self.public.access = public;
            self.public.merge(&mut self.library)?;
        }
        self.device.check(&self.snapshot.id).await?;
        if self.remembered {
            self.save(ui, false).await?;
        }
        self.publish(
            ui,
            channel,
            if fresh {
                Publish::Grant
            } else {
                Publish::Refresh
            },
        )
        .await
    }
}
