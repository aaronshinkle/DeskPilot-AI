//! Questions about whole windows: which one is in front, what lies at a place, and where the
//! windows of password managers are.

use x11rb::protocol::{
    shape::{ConnectionExt as _, SK, SO},
    xproto::{ClipOrdering, MapState},
};

use super::*;
use crate::desktop::private;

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
