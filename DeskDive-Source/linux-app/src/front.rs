//! The window in front. When a task starts, our own window steps aside, as it does on Windows.
//! Otherwise the AI would have to look past it, and "next tab" would go to DeskPilot itself.
//! It is not minimized: a minimized window may stop drawing, and the pill is drawn along with it.

/// What is known about one window. The list goes from the bottom to the top.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    pub id: u32,
    pub ours: bool,
    /// Minimized, on another workspace, or a panel, the desktop and the like.
    pub out_of_the_way: bool,
}

/// The highest window a person can see that is not one of ours.
pub fn next(windows: &[Seen]) -> Option<u32> {
    let fits = |w: &&Seen| !w.ours && !w.out_of_the_way && w.id != 0;
    windows.iter().rev().find(fits).map(|w| w.id)
}

/// How things stand once a task is about to start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Front {
    /// Another program is in front, so keys meant for it arrive there.
    pub other: bool,
    /// Our main window was in front and stepped aside. To be shown again at the end.
    pub back_to: Option<u32>,
}

/// Puts the window behind ours in front, if ours is there now. Takes at most half a second.
#[cfg(target_os = "linux")]
pub fn step_aside() -> Front {
    x11::step_aside().unwrap_or_default()
}
#[cfg(not(target_os = "linux"))]
pub fn step_aside() -> Front {
    Front::default()
}

/// The person is not there, and the AI would only see the lock screen.
#[cfg(target_os = "linux")]
pub fn locked() -> bool {
    use std::process::{Command, Stdio};
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    let says = |program: &str, args: &[&str]| {
        let done = Command::new(program).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output();
        done.ok().filter(|d| d.status.success()).map(|d| String::from_utf8_lossy(&d.stdout).to_lowercase())
    };
    // Each desktop has its own lock screen, and answers under its own name.
    let own = [("cinnamon", "org.cinnamon.ScreenSaver"), ("mate", "org.mate.ScreenSaver"), ("gnome", "org.gnome.ScreenSaver"), ("kde", "org.freedesktop.ScreenSaver")];
    if let Some((_, name)) = own.iter().find(|(d, _)| desktop.contains(d)) {
        let path = format!("/{}", name.replace('.', "/"));
        let method = format!("{name}.GetActive");
        let args = ["call", "--session", "--timeout", "1", "--dest", name, "--object-path", &path, "--method", &method];
        if let Some(answer) = says("gdbus", &args) {
            return answer.contains("true");
        }
    }
    let session = std::env::var("XDG_SESSION_ID").unwrap_or_else(|_| "self".into());
    says("loginctl", &["show-session", &session, "-p", "LockedHint"]).is_some_and(|a| a.contains("yes"))
}
#[cfg(not(target_os = "linux"))]
pub fn locked() -> bool {
    false
}

/// For the desktop this is the same as a moved mouse: the time until the screen goes dark begins anew.
pub fn stay_awake() {
    #[cfg(target_os = "linux")]
    std::thread::spawn(|| {
        use x11rb::{connection::Connection as _, protocol::xproto::{ConnectionExt as _, ScreenSaver}};
        if let Ok((conn, _)) = x11rb::connect(None) {
            let _ = conn.force_screen_saver(ScreenSaver::RESET);
            // Waits until the screen has it: the connection closes right after.
            let _ = conn.get_input_focus().ok().map(|c| c.reply());
            let _ = conn.flush();
        }
    });
}

/// Shows our main window again after a task.
pub fn come_back(window: u32) {
    #[cfg(target_os = "linux")]
    std::thread::spawn(move || x11::come_back(window));
    #[cfg(not(target_os = "linux"))]
    let _ = window;
}

#[cfg(target_os = "linux")]
mod x11 {
    use super::{Front, Seen, next};
    use crate::pill::{PILL_WINDOW_TITLE, main_window_title};
    use std::time::{Duration, Instant};
    use x11rb::{
        connection::Connection,
        protocol::xproto::{AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask},
        rust_connection::RustConnection,
        wrapper::ConnectionExt as _,
    };

    struct Screen {
        conn: RustConnection,
        root: u32,
    }

    impl Screen {
        fn open() -> Option<Self> {
            let (conn, number) = x11rb::connect(None).ok()?;
            let root = conn.setup().roots.get(number)?.root;
            Some(Self { conn, root })
        }

        fn atom(&self, name: &str) -> u32 {
            let asked = self.conn.intern_atom(false, name.as_bytes()).ok();
            asked.and_then(|c| c.reply().ok()).map_or(0, |r| r.atom)
        }

        /// The numbers in a property. Empty when it is not there.
        fn numbers(&self, window: u32, name: &str) -> Vec<u32> {
            let reply = self
                .conn
                .get_property(false, window, self.atom(name), AtomEnum::ANY, 0, 4096)
                .ok()
                .and_then(|c| c.reply().ok());
            reply
                .and_then(|r| r.value32().map(Iterator::collect))
                .unwrap_or_default()
        }

        fn title(&self, window: u32) -> String {
            let name = self.atom("_NET_WM_NAME");
            let reply = self
                .conn
                .get_property(false, window, name, AtomEnum::ANY, 0, 256)
                .ok()
                .and_then(|c| c.reply().ok());
            reply.map_or_else(String::new, |r| String::from_utf8_lossy(&r.value).into_owned())
        }

        fn active(&self) -> Option<u32> {
            let active = self.numbers(self.root, "_NET_ACTIVE_WINDOW");
            active.first().copied().filter(|&w| w != 0)
        }

        fn ours(&self, window: u32) -> bool {
            match self.numbers(window, "_NET_WM_PID").first() {
                Some(&pid) => pid == std::process::id(),
                None => {
                    let title = self.title(window);
                    title == PILL_WINDOW_TITLE || title == main_window_title()
                }
            }
        }

        fn windows(&self) -> Vec<Seen> {
            let hidden = self.atom("_NET_WM_STATE_HIDDEN");
            let ordinary = ["NORMAL", "DIALOG", "UTILITY"]
                .map(|kind| self.atom(&format!("_NET_WM_WINDOW_TYPE_{kind}")));
            let here = self.numbers(self.root, "_NET_CURRENT_DESKTOP");
            let seen = |id: u32| {
                let kinds = self.numbers(id, "_NET_WM_WINDOW_TYPE");
                let place = self.numbers(id, "_NET_WM_DESKTOP");
                let elsewhere = match (place.first(), here.first()) {
                    (Some(place), Some(here)) => place != here && *place != u32::MAX,
                    _ => false,
                };
                Seen {
                    id,
                    ours: self.ours(id),
                    out_of_the_way: elsewhere
                        || self.numbers(id, "_NET_WM_STATE").contains(&hidden)
                        || !(kinds.is_empty() || kinds.iter().any(|k| ordinary.contains(k))),
                }
            };
            let stack = self.numbers(self.root, "_NET_CLIENT_LIST_STACKING");
            stack.into_iter().map(seen).collect()
        }

        /// Asks the window manager as a task bar would, so that it does not refuse.
        fn raise(&self, window: u32) -> Option<()> {
            const TASK_BAR: u32 = 2;
            let now = self.active().unwrap_or(0);
            let kind = self.atom("_NET_ACTIVE_WINDOW");
            let ask = ClientMessageEvent::new(32, window, kind, [TASK_BAR, 0, now, 0, 0]);
            let to = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
            self.conn.send_event(false, self.root, to, ask).ok()?;
            self.conn.sync().ok()
        }
    }

    pub fn step_aside() -> Option<Front> {
        let screen = Screen::open()?;
        let active = screen.active()?;
        if !screen.ours(active) {
            return Some(Front {
                other: true,
                back_to: None,
            });
        }
        let Some(target) = next(&screen.windows()) else {
            return Some(Front::default());
        };
        let main = screen.title(active) == main_window_title();
        screen.raise(target)?;
        let until = Instant::now() + Duration::from_millis(500);
        while screen.active() != Some(target) {
            if Instant::now() > until {
                return Some(Front::default());
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        Some(Front {
            other: true,
            back_to: main.then_some(active),
        })
    }

    pub fn come_back(window: u32) {
        if let Some(screen) = Screen::open()
            && screen.ours(window)
        {
            screen.raise(window);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_highest_visible_window_of_another_program_is_next() {
        let window = |id| Seen { id, ..Default::default() };
        let ours = |id| Seen { ours: true, ..window(id) };
        let away = |id| Seen { out_of_the_way: true, ..window(id) };
        assert_eq!(next(&[away(1), window(2), window(3), away(4), ours(5), ours(6)]), Some(3));
        assert_eq!(next(&[window(2), ours(5), window(7), ours(6)]), Some(7));
        assert_eq!(next(&[away(1), ours(5), away(9), ours(6)]), None);
        assert_eq!(next(&[]), None);
    }
}
