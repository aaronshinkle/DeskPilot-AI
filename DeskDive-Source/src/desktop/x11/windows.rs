//! Questions about whole windows: which one is in front, what lies at a place, and where the
//! windows of password managers are.

use x11rb::protocol::{
    shape::{ConnectionExt as _, SK, SO},
    xproto::{ClipOrdering, GrabMode, GrabStatus, MapState},
};

use super::*;
use crate::desktop::{private, terminal};

/// The window in front.
pub(super) struct Front {
    pub window: Window,
    pub process: Option<u32>,
    pub class: String,
    pub title: String,
    pub bounds: Rect,
}

impl Front {
    pub(super) fn private(&self) -> bool {
        private::private(&self.class)
    }
}

/// One of the open windows, from the lowest to the topmost.
struct Open {
    private: bool,
    bounds: Rect,
    /// Nothing below it can be seen.
    solid: bool,
}

/// The parts of private windows that no other window hides.
fn visible(windows: &[Open]) -> Vec<Rect> {
    let mut areas = Vec::new();
    for (index, window) in windows.iter().enumerate().filter(|(_, window)| window.private) {
        let mut parts = vec![window.bounds];
        for cover in windows[index + 1..].iter().filter(|cover| cover.solid) {
            parts = parts.into_iter().flat_map(|part| private::without(part, cover.bounds)).collect();
        }
        areas.extend(parts);
    }
    areas
}

impl X11Desktop {
    pub(super) fn front(&self) -> Option<Front> {
        let info = self.focused().ok()??;
        let window = info.id.parse().ok()?;
        Some(Front {
            window,
            process: self.number(window, b"_NET_WM_PID").ok().flatten(),
            class: info.app.unwrap_or_default(),
            title: info.title,
            bounds: info.bounds?,
        })
    }

    /// A property that holds one number.
    fn number(&self, window: Window, name: &[u8]) -> XResult<Option<u32>> {
        let atom = self.conn.intern_atom(true, name)?.reply()?.atom;
        if atom == x11rb::NONE {
            return Ok(None);
        }
        let reply = self.conn.get_property(false, window, atom, AtomEnum::CARDINAL, 0, 1)?.reply()?;
        Ok(reply.value32().and_then(|mut values| values.next()))
    }

    /// The window directly on the desktop that holds this one: the frame of the window manager.
    fn outermost(&self, mut window: Window) -> XResult<Window> {
        for _ in 0..32 {
            let parent = self.conn.query_tree(window)?.reply()?.parent;
            if parent == self.root || parent == x11rb::NONE {
                break;
            }
            window = parent;
        }
        Ok(window)
    }

    /// The pill that lies over this place. The model never sees it.
    fn pill_at(&self, x: i32, y: i32) -> Option<Window> {
        let huds = ScreenKey::new(self.screen, self.root).huds();
        huds.windows.iter().filter(|hud| hud.visible).map(|hud| hud.pill).find(|&pill| {
            let place = || -> XResult<bool> {
                let size = self.conn.get_geometry(pill)?.reply()?;
                let at = self.conn.translate_coordinates(pill, self.root, 0, 0)?.reply()?;
                let inside = |v: i32, from: i16, long: u16| (0..i32::from(long)).contains(&(v - i32::from(from)));
                Ok(inside(x, at.dst_x, size.width) && inside(y, at.dst_y, size.height))
            };
            place().unwrap_or(false)
        })
    }

    /// What the model wants to press lies behind the pill, so the pill lets the mouse through until
    /// `pill_back`. The person's own clicks reach it before and after.
    pub(super) fn reach_behind_pill(&self) -> XResult<()> {
        let pointer = self.conn.query_pointer(self.root)?.reply()?;
        let Some(pill) = self.pill_at(pointer.root_x.into(), pointer.root_y.into()) else {
            return Ok(());
        };
        let mut windows = vec![pill];
        let frame = self.outermost(pill)?;
        if frame != pill {
            windows.push(frame);
        }
        let mut open = self.let_through.lock().unwrap();
        for window in windows {
            // First, so that a failure half way is put right as well.
            open.push(window);
            self.conn
                .shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, window, 0, 0, &[])?
                .check()?;
        }
        Ok(())
    }

    pub(super) fn pill_back(&self) {
        for window in self.let_through.lock().unwrap().drain(..) {
            // It may be closed by now.
            let _ = self
                .conn
                .shape_mask(SO::SET, SK::INPUT, window, 0, 0, x11rb::NONE)
                .map(|request| request.check());
        }
    }

    /// An open menu is a window of its own.
    pub(super) fn is_front_at(&self, (x, y): (i32, i32)) -> XResult<bool> {
        let (Ok(x), Ok(y)) = (i16::try_from(x), i16::try_from(y)) else {
            return Ok(false);
        };
        let there = self.conn.translate_coordinates(self.root, self.root, x, y)?.reply()?.child;
        let Some(front) = self.front() else {
            return Ok(false);
        };
        if self.pill_at(x.into(), y.into()).is_some() {
            // Behind the pill. Then the window in front counts when it reaches there.
            let size = self.conn.get_geometry(front.window)?.reply()?;
            let at = self.conn.translate_coordinates(self.root, front.window, x, y)?.reply()?;
            return Ok((0..size.width as i16).contains(&at.dst_x) && (0..size.height as i16).contains(&at.dst_y));
        }
        Ok(there != x11rb::NONE && there == self.outermost(front.window)?)
    }

    pub(super) fn open_terminals(&self) -> Arc<[Window]> {
        let open = self.enumerate_windows().unwrap_or_default().into_iter();
        let is_one = |name: &Option<String>| name.as_deref().is_some_and(terminal::is_one);
        open.filter(|w| is_one(&w.app) || is_one(&w.class)).filter_map(|w| w.id.parse().ok()).collect()
    }

    /// The keyboard would reach a terminal that is not part of the task.
    pub(super) fn spared_in_front(&self) -> bool {
        terminal::closed()
            && !self.terminals.is_empty()
            && self.front().is_some_and(|front| self.terminals.contains(&front.window))
            && !self.menu_open()
    }

    /// The mouse would press on such a terminal, or on its title bar.
    pub(super) fn spared_at_pointer(&self) -> bool {
        let hit = || -> XResult<bool> {
            let pointer = self.conn.query_pointer(self.root)?.reply()?;
            let (x, y) = (pointer.root_x, pointer.root_y);
            if self.pill_at(x.into(), y.into()).is_some() {
                // The click goes to what is behind the pill.
                return Ok(self.front().is_some_and(|front| {
                    self.terminals.contains(&front.window) && front.bounds.contains(x.into(), y.into())
                }));
            }
            let there = pointer.child;
            for &window in self.terminals.iter() {
                // One that was closed since then has no answer.
                if there != x11rb::NONE && self.outermost(window).is_ok_and(|frame| frame == there) {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        terminal::closed() && !self.terminals.is_empty() && hit().unwrap_or(false) && !self.menu_open()
    }

    /// The menu of the desktop is no window of its own: the terminal behind it still counts as the
    /// one in front. But while a menu is open, it holds the keyboard.
    fn menu_open(&self) -> bool {
        let ask = || -> XResult<bool> {
            let status = self
                .conn
                .grab_keyboard(true, self.root, x11rb::CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC)?
                .reply()?
                .status;
            if status == GrabStatus::SUCCESS {
                self.conn.ungrab_keyboard(x11rb::CURRENT_TIME)?.check()?;
            }
            Ok(status == GrabStatus::ALREADY_GRABBED)
        };
        ask().unwrap_or(false)
    }

    pub(super) fn refuse(&self) -> DesktopError {
        crate::diary::note("Not done: the AI wanted to use a terminal that was open before the task.");
        DesktopError::InvalidInput(terminal::REFUSED.into())
    }

    /// The visible parts of all password manager windows, in screen pixels.
    pub(super) fn private_areas(&self) -> XResult<Vec<Rect>> {
        let conn = &*self.conn;
        let list = conn.intern_atom(true, b"_NET_CLIENT_LIST_STACKING")?;
        let see_through = conn.intern_atom(true, b"_NET_WM_WINDOW_OPACITY")?;
        let (list, see_through) = (list.reply()?.atom, see_through.reply()?.atom);
        if list == x11rb::NONE {
            return Ok(Vec::new());
        }
        let clients = conn.get_property(false, self.root, list, AtomEnum::WINDOW, 0, u32::MAX)?.reply()?;
        let clients: Vec<Window> = clients.value32().into_iter().flatten().collect();
        let mut classes = Vec::with_capacity(clients.len());
        for &client in &clients {
            classes.push(conn.get_property(false, client, AtomEnum::WM_CLASS, AtomEnum::ANY, 0, 256)?);
        }
        // A window that closed in between has no answer.
        let private: Vec<bool> = classes
            .into_iter()
            .map(|class| {
                class.reply().is_ok_and(|reply| {
                    let (instance, class) = crate::desktop::focus::parse_x11_wm_class(&reply.value);
                    [instance, class].into_iter().flatten().any(|name| private::private(&name))
                })
            })
            .collect();
        // Nearly always. Only then is the rest worth asking.
        if !private.contains(&true) {
            return Ok(Vec::new());
        }
        // Our pill is not in the picture, so it hides nothing there.
        let huds = ScreenKey::new(self.screen, self.root).huds();
        let mut open = Vec::new();
        for (&client, private) in clients.iter().zip(private) {
            let Ok(looks) = conn.get_window_attributes(client)?.reply() else {
                continue;
            };
            let Ok(size) = conn.get_geometry(client)?.reply() else {
                continue;
            };
            let Ok(at) = conn.translate_coordinates(client, self.root, 0, 0)?.reply() else {
                continue;
            };
            if looks.map_state != MapState::VIEWABLE {
                continue;
            }
            let faded = see_through != x11rb::NONE
                && conn
                    .get_property(false, client, see_through, AtomEnum::CARDINAL, 0, 1)?
                    .reply()
                    .is_ok_and(|reply| reply.value_len > 0);
            open.push(Open {
                private,
                bounds: Rect {
                    x: at.dst_x.into(),
                    y: at.dst_y.into(),
                    width: size.width.into(),
                    height: size.height.into(),
                },
                // 32 bits: it can have a shadow or be see-through in places.
                solid: size.depth != 32 && !faded && huds.owner(client).is_none(),
            });
        }
        Ok(visible(&open))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a hidden desktop with a window manager and one open terminal, never on a person's own:
    /// it presses keys. DESKPILOT_HIDDEN_DESKTOP must name that display.
    #[tokio::test]
    #[ignore = "needs a hidden Cinnamon desktop with an open terminal"]
    async fn an_open_terminal_is_left_alone_and_the_pill_stays_above() {
        use crate::desktop::{CaptureRequest, DesktopBackend, NormPoint, Primitive};
        use x11rb::wrapper::ConnectionExt as _;
        assert_eq!(std::env::var("DESKPILOT_HIDDEN_DESKTOP").unwrap(), std::env::var("DISPLAY").unwrap());
        let nap = |ms| tokio::time::sleep(std::time::Duration::from_millis(ms));
        terminal::guard(true);
        let desktop = X11Desktop::new().unwrap();
        assert_eq!(desktop.terminals.len(), 1);
        let bounds = desktop.front().unwrap().bounds;
        let chord = |keys: &[&str]| Primitive::Key { chord: keys.iter().map(|k| k.to_string()).collect() };
        let act = async |primitive| {
            let id = desktop.observe(CaptureRequest::default()).await.unwrap().observation_id;
            let done = desktop.apply(id, primitive, Default::default()).await;
            nap(900).await;
            done.map(|_| ()).map_err(|e| e.to_string())
        };
        let refused = |done: Result<(), String>| assert!(done.unwrap_err().contains("open before the task"));
        refused(act(chord(&["Ctrl", "c"])).await);
        refused(act(chord(&["Ctrl", "Shift", "t"])).await);
        refused(act(chord(&["Alt", "F4"])).await);
        refused(act(Primitive::Text("exit\n".into())).await);
        let screen = desktop.monitors().unwrap()[0].bounds;
        let click = |x, y| Primitive::Click {
            point: NormPoint::from_pixel(screen, x, y).unwrap(),
            button: MouseButton::Left,
            count: 1,
        };
        let middle = bounds.x + bounds.width as i32 / 2;
        refused(act(click(middle, bounds.y + 60)).await);
        refused(act(click(middle, bounds.y - 8)).await);

        // The menu over it is not the terminal.
        act(chord(&["Super"])).await.unwrap();
        assert!(desktop.menu_open());
        act(Primitive::Text("calc".into())).await.unwrap();
        act(chord(&["Escape"])).await.unwrap();
        if desktop.menu_open() {
            act(chord(&["Escape"])).await.unwrap();
        }
        assert!(!desktop.menu_open());

        // The pill: hidden for a picture and shown again, it is still above and takes no keys.
        let (conn, pill) = (&*desktop.conn, desktop.conn.generate_id().unwrap());
        let looks = xproto::CreateWindowAux::new().background_pixel(0xff0000);
        conn.create_window(0, pill, desktop.root, 300, 100, 200, 40, 0, xproto::WindowClass::INPUT_OUTPUT, 0, &looks)
            .unwrap();
        conn.change_property8(xproto::PropMode::REPLACE, pill, AtomEnum::WM_NAME, AtomEnum::STRING, b"pill").unwrap();
        stay_above(conn, pill, &[]).unwrap();
        conn.map_window(pill).unwrap().check().unwrap();
        nap(500).await;
        let registration = ExternalPillRegistration::register(pill).unwrap();
        let hook = ScreenKey::new(desktop.screen, desktop.root).huds().windows[0].hook.clone();
        let above = state_atom(conn, "_NET_WM_STATE_ABOVE").unwrap();
        let is_above = || window_states(conn, pill).unwrap().contains(&above);
        for _ in 0..3 {
            hook(true).unwrap();
            nap(100).await;
            hook(false).unwrap();
            nap(500).await;
            assert!(is_above());
            assert_ne!(desktop.front().unwrap().window, pill, "the pill took the keyboard");
        }
        // Whatever else takes it down, it comes back.
        conn.unmap_window(pill).unwrap().check().unwrap();
        nap(200).await;
        conn.map_window(pill).unwrap().check().unwrap();
        nap(500).await;
        assert!(!is_above());
        registration.keep_above();
        nap(300).await;
        assert!(is_above());
        drop(registration);
        conn.destroy_window(pill).unwrap().check().unwrap();
        nap(500).await;

        // A terminal of its own, and later the old one because the person speaks of it.
        assert!(std::process::Command::new("gnome-terminal").status().unwrap().success());
        nap(2500).await;
        assert!(!desktop.terminals.contains(&desktop.front().unwrap().window));
        act(Primitive::Text("echo own\n".into())).await.unwrap();
        act(chord(&["Alt", "F4"])).await.unwrap();
        nap(1000).await;
        refused(act(Primitive::Text("echo no\n".into())).await);
        terminal::heard("Type it into the terminal");
        act(Primitive::Text("echo yes > said\n".into())).await.unwrap();
        terminal::guard(false);
    }

    #[test]
    fn only_what_shows_of_a_password_manager_is_covered() {
        let rect = |x, y, width, height| Rect { x, y, width, height };
        let window = |private, bounds, solid| Open { private, bounds, solid };
        let below = window(true, rect(0, 0, 100, 100), true);
        // One in front hides half of it, a see-through one nothing. One behind it does not count.
        let areas = visible(&[
            window(false, rect(0, 0, 100, 100), true),
            below,
            window(false, rect(50, 0, 100, 100), true),
            window(false, rect(0, 0, 100, 100), false),
        ]);
        assert_eq!(areas, [rect(0, 0, 50, 100)]);
        assert!(visible(&[window(false, rect(0, 0, 9, 9), true)]).is_empty());
    }
}
