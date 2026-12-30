use super::{
    commands::{Command, Flag, Inbox, Request, Sender},
    platform,
    view::View,
};
use tauri::{
    AppHandle, Emitter, Manager, Wry,
    image::Image,
    menu::{CheckMenuItem, MenuBuilder, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct TrayStatus {
    pub signed_in: bool,
    pub active: bool,
    pub has_update: bool,
}

#[derive(Default)]
pub(super) struct TrayDisplay {
    active: Option<bool>,
    tooltip: &'static str,
}

impl TrayDisplay {
    pub(super) fn tooltip_for(status: TrayStatus) -> &'static str {
        match (status.signed_in, status.active, status.has_update) {
            (false, _, true) => "VRC Together · Sign in · Update ready",
            (false, _, false) => "VRC Together · Sign in",
            (true, true, true) => "VRC Together · On · Update ready",
            (true, false, true) => "VRC Together · Paused · Update ready",
            (true, true, false) => "VRC Together · On",
            (true, false, false) => "VRC Together · Paused",
        }
    }

    pub(super) fn update(&mut self, status: TrayStatus) -> (Option<bool>, Option<&'static str>) {
        let icon = if self.active != Some(status.active) {
            self.active = Some(status.active);
            Some(status.active)
        } else {
            None
        };
        let next = Self::tooltip_for(status);
        let tooltip = if self.tooltip != next {
            self.tooltip = next;
            Some(next)
        } else {
            None
        };
        (icon, tooltip)
    }
}

pub struct Tray {
    icon: TrayIcon,
    invite: MenuItem<Wry>,
    stop_controls: MenuItem<Wry>,
    auto: CheckMenuItem<Wry>,
    incoming: CheckMenuItem<Wry>,
    redirect: CheckMenuItem<Wry>,
    open: MenuItem<Wry>,
    show_on_launch: CheckMenuItem<Wry>,
    update: MenuItem<Wry>,
    features: Option<(bool, bool, bool, bool)>,
    has_update: bool,
    display: TrayDisplay,
    invite_label: String,
    update_label: String,
}

fn image(active: bool) -> tauri::Result<Image<'static>> {
    let image = Image::from_bytes(include_bytes!("../../icons/32x32.png"))?;
    if active {
        return Ok(image);
    }
    let mut pixels = image.rgba().to_vec();
    for p in pixels.as_chunks_mut::<4>().0 {
        if p[2] > 128 {
            p[..3].copy_from_slice(&[155, 165, 183]);
        }
    }
    Ok(Image::new_owned(pixels, image.width(), image.height()))
}

fn invite_menu_label(v: &View) -> String {
    if v.sending {
        if let Some(p) = v.invite_progress {
            return format!("Inviting ({}/{})…", p.current, p.total);
        }
        return "Sending invite…".into();
    }
    if v.active_count == 1
        && let Some(member) = v
            .party
            .iter()
            .find(|m| m.active && m.status != super::view::MemberStatus::Yourself)
    {
        let short: String = member.name.chars().take(28).collect();
        return format!("Invite {short}");
    }
    if v.active_count > 1 {
        return format!("Invite party ({})", v.active_count);
    }
    "Invite party".into()
}

impl Tray {
    pub fn new(app: &AppHandle, tx: Sender) -> tauri::Result<Self> {
        let check = |id: &str, text: &str| {
            CheckMenuItem::with_id(app, id, text, false, false, None::<&str>)
        };
        let invite = MenuItem::with_id(app, "invite", "Invite party", false, None::<&str>)?;
        let stop_controls = MenuItem::with_id(
            app,
            "stop-controls",
            "End avatar session",
            false,
            None::<&str>,
        )?;
        let auto = check("auto", "Invite on world change")?;
        let incoming = check("incoming", "Open party invites")?;
        let redirect = check("redirect", "Redirect Go Home")?;
        let open = MenuItem::with_id(app, "home", "Open shared home", false, None::<&str>)?;
        let show_on_launch = check("launch", "Show when VRChat starts")?;
        let update = MenuItem::with_id(app, "update", "Install update", false, None::<&str>)?;
        let icon = TrayIconBuilder::with_id("together")
            .icon(image(false)?)
            .tooltip("VRC Together")
            .show_menu_on_left_click(false)
            .on_tray_icon_event(|tray, event| {
                if matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                ) {
                    platform::show(tray.app_handle(), true);
                }
            })
            .on_menu_event(move |app, event| {
                let toggle = |flag| Command::Switch {
                    flag,
                    enabled: None,
                };
                let action = match event.id().as_ref() {
                    "show" => {
                        platform::show(app, true);
                        return;
                    }
                    "avatars" => {
                        platform::show(app, true);
                        let _ = app.emit_to(
                            tauri::EventTarget::webview_window("main"),
                            "navigate",
                            "avatars",
                        );
                        return;
                    }
                    "stop-controls" => {
                        app.state::<super::controls::Controls>().pause_all(app);
                        return;
                    }
                    "invite" => Command::Invite { id: None },
                    "auto" => toggle(Flag::AutoInvite),
                    "incoming" => toggle(Flag::OpenInvites),
                    "home" => Command::OpenHome,
                    "redirect" => toggle(Flag::RedirectHome),
                    "launch" => toggle(Flag::ShowOnLaunch),
                    "update" => Command::InstallUpdate,
                    "quit" => Command::Quit,
                    _ => return,
                };
                let _ = tx.try_send(Inbox::Request(Request {
                    action,
                    reply: None,
                }));
            })
            .build(app)?;
        Ok(Self {
            icon,
            invite,
            stop_controls,
            auto,
            incoming,
            redirect,
            open,
            show_on_launch,
            update,
            features: None,
            has_update: false,
            display: TrayDisplay::default(),
            invite_label: "Invite party".into(),
            update_label: "Install update".into(),
        })
    }

    pub fn refresh(&mut self, v: &View) -> tauri::Result<()> {
        let cfg = &v.settings;
        let signed_in = v.account.is_some();
        let features = (
            signed_in,
            cfg.party_enabled,
            cfg.home_enabled,
            cfg.avatars_enabled,
        );
        let has_update = v.update.ready.is_some();
        let update_changed = self.has_update != has_update;
        if self.features != Some(features) || update_changed {
            let mut menu =
                MenuBuilder::new(self.icon.app_handle()).text("show", "Open VRC Together");
            if signed_in {
                if cfg.party_enabled {
                    menu = menu
                        .separator()
                        .item(&self.invite)
                        .item(&self.auto)
                        .item(&self.incoming);
                }
                if cfg.home_enabled {
                    menu = menu.separator().item(&self.open).item(&self.redirect);
                }
                if cfg.avatars_enabled {
                    menu = menu
                        .separator()
                        .text("avatars", "Avatar controls")
                        .item(&self.stop_controls);
                }
                menu = menu.separator().item(&self.show_on_launch);
            } else {
                menu = menu.separator();
            }
            if has_update {
                menu = menu.item(&self.update);
            }
            self.icon
                .set_menu(Some(menu.text("quit", "Quit").build()?))?;
            self.features = Some(features);
            self.has_update = has_update;
        }
        if let Some(version) = v.update.ready.as_deref() {
            let update_label = format!("Update to {version}");
            if self.update_label != update_label {
                self.update.set_text(&update_label)?;
                self.update_label = update_label;
            }
            self.update.set_enabled(!v.running && !v.steam_busy)?;
        }
        let label = invite_menu_label(v);
        if self.invite_label != label {
            self.invite.set_text(&label)?;
            self.invite_label = label;
        }
        self.stop_controls
            .set_enabled(signed_in && v.controls_active)?;
        self.invite.set_enabled(signed_in && v.can_invite)?;
        self.auto.set_enabled(signed_in && v.can_auto)?;
        self.auto.set_checked(v.auto_invite)?;
        self.incoming
            .set_enabled(signed_in && !cfg.friends.is_empty())?;
        self.incoming.set_checked(cfg.open_invites)?;
        self.open
            .set_enabled(signed_in && cfg.home.is_some() && !v.at_home && !v.opening)?;
        self.redirect.set_enabled(signed_in && cfg.home.is_some())?;
        self.redirect.set_checked(cfg.redirect_home)?;
        self.show_on_launch.set_enabled(signed_in)?;
        self.show_on_launch.set_checked(cfg.show_on_launch)?;
        let active = signed_in
            && (v.controls_active
                || v.auto_invite
                || (cfg.open_invites && cfg.has_active_friends())
                || (cfg.home_enabled && cfg.redirect_home));
        let (next_icon, next_tooltip) = self.display.update(TrayStatus {
            signed_in,
            active,
            has_update,
        });
        if let Some(icon_active) = next_icon {
            self.icon.set_icon(Some(image(icon_active)?))?;
        }
        if let Some(tooltip) = next_tooltip {
            self.icon.set_tooltip(Some(tooltip))?;
        }
        Ok(())
    }
}
