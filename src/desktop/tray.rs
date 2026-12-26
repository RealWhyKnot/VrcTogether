use super::{
    commands::{Command, Flag, Request, Sender},
    platform,
    view::View,
};
use tauri::{
    AppHandle, Manager, Wry,
    image::Image,
    menu::{CheckMenuItem, MenuBuilder, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent},
};

pub struct Tray {
    icon: TrayIcon,
    invite: MenuItem<Wry>,
    stop_controls: MenuItem<Wry>,
    auto: CheckMenuItem<Wry>,
    incoming: CheckMenuItem<Wry>,
    redirect: CheckMenuItem<Wry>,
    open: MenuItem<Wry>,
    show_on_launch: CheckMenuItem<Wry>,
    active: Option<bool>,
    invite_label: String,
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
        let menu = MenuBuilder::new(app)
            .text("show", "Open VRC Together")
            .separator()
            .item(&invite)
            .item(&auto)
            .item(&incoming)
            .separator()
            .item(&open)
            .item(&redirect)
            .separator()
            .text("avatars", "Avatar controls")
            .item(&stop_controls)
            .item(&show_on_launch)
            .text("quit", "Quit")
            .build()?;
        let icon = TrayIconBuilder::with_id("together")
            .icon(image(false)?)
            .tooltip("VRC Together")
            .menu(&menu)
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
                        super::controls::open_window(app, true);
                        return;
                    }
                    "stop-controls" => {
                        app.state::<super::controls::Controls>().stop(app);
                        return;
                    }
                    "invite" => Command::Invite { id: None },
                    "auto" => toggle(Flag::AutoInvite),
                    "incoming" => toggle(Flag::OpenInvites),
                    "home" => Command::OpenHome,
                    "redirect" => toggle(Flag::RedirectHome),
                    "launch" => toggle(Flag::ShowOnLaunch),
                    "quit" => Command::Quit,
                    _ => return,
                };
                let _ = tx.try_send(Request {
                    action,
                    reply: None,
                });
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
            active: None,
            invite_label: "Invite party".into(),
        })
    }

    pub fn refresh(&mut self, v: &View) -> tauri::Result<()> {
        let cfg = &v.settings;
        let label = invite_menu_label(v);
        if self.invite_label != label {
            self.invite.set_text(&label)?;
            self.invite_label = label;
        }
        self.stop_controls.set_enabled(v.controls_active)?;
        self.invite.set_enabled(v.can_invite)?;
        self.auto.set_enabled(v.can_auto)?;
        self.auto.set_checked(v.auto_invite)?;
        self.incoming.set_enabled(!cfg.friends.is_empty())?;
        self.incoming.set_checked(cfg.open_invites)?;
        self.open
            .set_enabled(cfg.home.is_some() && v.running && !v.at_home && !v.opening)?;
        self.redirect.set_enabled(cfg.home.is_some())?;
        self.redirect.set_checked(cfg.redirect_home)?;
        self.show_on_launch.set_enabled(true)?;
        self.show_on_launch.set_checked(cfg.show_on_launch)?;
        let active =
            v.auto_invite || (cfg.open_invites && cfg.has_active_friends()) || cfg.redirect_home;
        if self.active != Some(active) {
            self.icon.set_icon(Some(image(active)?))?;
            self.icon.set_tooltip(Some(if active {
                "VRC Together · On"
            } else {
                "VRC Together · Paused"
            }))?;
            self.active = Some(active);
        }
        Ok(())
    }
}
