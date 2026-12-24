//! Reads the names and places of the controls in the front window, for `desktop::aim` and
//! `desktop::listing`, from the accessibility service that every Linux desktop has (AT-SPI).
//! It runs on its own thread while the model looks at the picture, like `win32::controls`.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{Condvar, Mutex, OnceLock},
    time::Duration,
};

use futures::future::join_all;
use zbus::{Connection as Bus, OwnedObjectPath, Variant};

use super::{X11Desktop, windows::Front};
use crate::desktop::{
    aim::{self, Control},
    listing, roles,
};

/// More than this is a huge page. Its first controls are enough, and the rest counts as unknown.
const MOST: usize = 500;
/// A program that does not answer must not hold the thread for long.
const PATIENCE: Duration = Duration::from_millis(800);
/// How deep and wide to look in programs that cannot be asked for their controls at once.
const DEEP: usize = 30;
const WIDE: usize = 2000;

const LIST: &str = "org.a11y.atspi.Registry";
const ROOT: &str = "/org/a11y/atspi/accessible/root";
const OBJECT: &str = "org.a11y.atspi.Accessible";
const PLACE: &str = "org.a11y.atspi.Component";
const SEARCH: &str = "org.a11y.atspi.Collection";

/// A program's address on the bus, and the object there.
type Object = (String, OwnedObjectPath);
type Place = (i32, i32, i32, i32);

#[derive(Default)]
struct Board {
    /// Counts pictures. A list only counts for the newest one.
    wanted: u64,
    done: u64,
    window: u32,
    controls: Vec<Control>,
}

static BOARD: Mutex<Board> = Mutex::new(Board {
    wanted: 0,
    done: 0,
    window: 0,
    controls: Vec::new(),
});
static WAKE: Condvar = Condvar::new();

fn board() -> std::sync::MutexGuard<'static, Board> {
    BOARD.lock().unwrap_or_else(|p| p.into_inner())
}

/// A new picture was taken: read the front window for it.
pub(super) fn look(desktop: &X11Desktop) {
    if !aim::wanted() {
        return;
    }
    static THREAD: OnceLock<bool> = OnceLock::new();
    let runs = *THREAD.get_or_init(|| {
        let desktop = desktop.clone();
        std::thread::Builder::new()
            .name("control-names".into())
            .spawn(move || work(&desktop))
            .is_ok()
    });
    if runs {
        let mut board = board();
        board.wanted += 1;
        listing::asked();
        drop(board);
        WAKE.notify_one();
    }
}

/// The list for the newest picture, if it is ready and the same window is still in front.
pub(super) fn latest(desktop: &X11Desktop) -> Vec<Control> {
    let front = desktop.front().map_or(0, |front| front.window);
    let board = board();
    if board.done == board.wanted && board.window == front && front != 0 {
        board.controls.clone()
    } else {
        Vec::new()
    }
}

/// Whether the front window was read since the newest picture, whatever came out of it.
pub(super) fn ready() -> bool {
    let board = board();
    board.done == board.wanted
}

fn work(desktop: &X11Desktop) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    let mut reader = Reader::default();
    loop {
        let turn = {
            let mut board = board();
            while board.wanted == board.done {
                board = WAKE.wait(board).unwrap_or_else(|p| p.into_inner());
            }
            board.wanted
        };
        let front = desktop.front();
        let (controls, ids) = match (&runtime, &front) {
            // The names in a password manager are nobody's business, like its picture.
            (Ok(runtime), Some(front)) if !front.private() => runtime.block_on(reader.look(front)),
            _ => Default::default(),
        };
        let mut board = board();
        board.done = turn;
        board.window = front.map_or(0, |front| front.window);
        if board.wanted == turn {
            listing::read(&controls, &ids);
        }
        board.controls = controls;
        drop(board);
        // Only pictures and clicks ask, so a short rest is enough. A click may be waiting for the next list.
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[derive(Default)]
struct Reader {
    bus: Option<Bus>,
    /// The reason was told already.
    told: bool,
    /// Whether files open with a double click, by the class of the window.
    double: HashMap<String, bool>,
}

impl Reader {
    async fn look(&mut self, front: &Front) -> (Vec<Control>, Vec<u64>) {
        if self.bus.is_none() {
            match tokio::time::timeout(PATIENCE * 3, connect()).await {
                Ok(Ok(bus)) => self.bus = Some(bus),
                failed => {
                    if !std::mem::replace(&mut self.told, true) {
                        let why = failed.map_or("no answer".into(), |f| f.err().map_or(String::new(), |e| e.to_string()));
                        crate::diary::note(format!("Linux does not tell the names of buttons ({why}). The AI aims by sight alone."));
                    }
                    return Default::default();
                }
            }
        }
        let files = roles::holds_files(&front.class);
        let double = files && self.opens_with_two(&front.class).await;
        let Some(bus) = &self.bus else {
            return Default::default();
        };
        match tokio::time::timeout(PATIENCE, read(bus, front, files, double)).await {
            Ok(Ok(found)) => found,
            // The connection may be gone, for example after the service was restarted.
            Ok(Err(zbus::Error::InputOutput(_))) => {
                self.bus = None;
                Default::default()
            }
            _ => Default::default(),
        }
    }

    async fn opens_with_two(&mut self, class: &str) -> bool {
        if let Some(known) = self.double.get(class) {
            return *known;
        }
        let double = match roles::single_click(class) {
            Some((ask, yes)) => {
                let asked = tokio::process::Command::new(ask[0]).args(&ask[1..]).kill_on_drop(true).output();
                let answer = tokio::time::timeout(PATIENCE, asked).await;
                !answer.is_ok_and(|a| a.is_ok_and(|a| String::from_utf8_lossy(&a.stdout).trim() == yes))
            }
            None => true,
        };
        self.double.insert(class.into(), double);
        double
    }
}

/// Programs only tell what they show once the desktop's accessibility service is switched on.
/// It belongs to the person's own session and needs no administrator.
async fn connect() -> zbus::Result<Bus> {
    const SERVICE: &str = "org.a11y.Bus";
    const AT: &str = "/org/a11y/bus";
    let session = Bus::session().await?;
    let asked = ("org.a11y.Status", "IsEnabled");
    let on = session
        .call_method(Some(SERVICE), AT, Some("org.freedesktop.DBus.Properties"), "Get", &asked)
        .await
        .and_then(|reply| Ok(reply.body().deserialize::<zbus::OwnedVariant>()?))
        .is_ok_and(|value| bool::try_from(value).unwrap_or(false));
    if !on {
        let body = ("org.a11y.Status", "IsEnabled", Variant::from(true));
        session
            .call_method(Some(SERVICE), AT, Some("org.freedesktop.DBus.Properties"), "Set", &body)
            .await?;
        crate::diary::note("Switched on the accessibility service of Linux, so that programs tell the names of their buttons. Programs that were open before may need to be started again for this.");
    }
    let reply = session.call_method(Some(SERVICE), AT, Some(SERVICE), "GetAddress", &()).await?;
    let address: String = reply.body().deserialize()?;
    zbus::connection::Builder::address(address.as_str()).method_timeout(PATIENCE).build().await
}

async fn children(bus: &Bus, (name, path): &Object) -> zbus::Result<Vec<Object>> {
    let reply = bus.call_method(Some(name.as_str()), path, Some(OBJECT), "GetChildren", &()).await?;
    reply.body().deserialize()
}

async fn role(bus: &Bus, (name, path): &Object) -> zbus::Result<u32> {
    let reply = bus.call_method(Some(name.as_str()), path, Some(OBJECT), "GetRole", &()).await?;
    reply.body().deserialize()
}

async fn states(bus: &Bus, (name, path): &Object) -> zbus::Result<Vec<u32>> {
    let reply = bus.call_method(Some(name.as_str()), path, Some(OBJECT), "GetState", &()).await?;
    reply.body().deserialize()
}

/// In pixels of the whole desktop, as far as the program knows them.
async fn place(bus: &Bus, (name, path): &Object) -> zbus::Result<Place> {
    let reply = bus.call_method(Some(name.as_str()), path, Some(PLACE), "GetExtents", &0u32).await?;
    reply.body().deserialize()
}

async fn title(bus: &Bus, (name, path): &Object) -> zbus::Result<String> {
    let reply = bus
        .call_method(Some(name.as_str()), path, Some("org.freedesktop.DBus.Properties"), "Get", &(OBJECT, "Name"))
        .await?;
    let value: zbus::OwnedVariant = reply.body().deserialize()?;
    Ok(String::try_from(value).unwrap_or_default())
}

async fn process(bus: &Bus, name: &str) -> Option<u32> {
    let reply = bus
        .call_method(Some("org.freedesktop.DBus"), "/org/freedesktop/DBus", Some("org.freedesktop.DBus"), "GetConnectionUnixProcessID", &name)
        .await
        .ok()?;
    reply.body().deserialize().ok()
}

/// The front window as the service knows it, and how many pixels one of its units is.
async fn window(bus: &Bus, front: &Front) -> zbus::Result<Option<(Object, i32)>> {
    let root = (LIST.to_owned(), OwnedObjectPath::try_from(ROOT)?);
    let programs = children(bus, &root).await?;
    let owners = join_all(programs.iter().map(|(name, _)| process(bus, name))).await;
    let same = |owner: &Option<u32>| owner.is_some() && *owner == front.process;
    // A program in a sandbox has another number inside than outside. Then its title must do.
    let sure = owners.iter().any(same);
    let candidates = programs.iter().zip(&owners).filter(|(_, owner)| !sure || same(owner)).map(|(p, _)| p);
    let windows = join_all(candidates.map(|program| children(bus, program))).await;
    let windows: Vec<Object> = windows.into_iter().flatten().flatten().take(200).collect();
    let mut best: Option<(u8, Object, i32)> = None;
    let asked = windows.iter().map(|w| async move { (states(bus, w).await, title(bus, w).await, place(bus, w).await) });
    for (window, (states, title, place)) in windows.iter().zip(join_all(asked).await) {
        let (Ok(states), Ok(place)) = (states, place) else {
            continue;
        };
        let Some(scale) = roles::scale(place, front.bounds) else {
            continue;
        };
        let active = roles::has(&states, roles::ACTIVE);
        let named = title.is_ok_and(|title| !title.is_empty() && title == front.title);
        let score = u8::from(active) * 2 + u8::from(named);
        if score > 0 && (sure || named) || sure && windows.len() == 1 {
            if best.as_ref().is_none_or(|(known, ..)| *known < score) {
                best = Some((score, window.clone(), scale));
            }
        }
    }
    Ok(best.map(|(_, window, scale)| (window, scale)))
}

/// All controls of the window that are on the screen, asked for at once.
async fn search(bus: &Bus, (name, path): &Object, files: bool) -> zbus::Result<Vec<Object>> {
    const ALL: i32 = 1;
    const ANY: i32 = 2;
    const IN_ORDER: u32 = 1;
    let nothing: HashMap<String, String> = HashMap::new();
    let rule = (
        roles::states(&[roles::SHOWING]),
        ALL,
        nothing,
        ALL,
        roles::wanted(files),
        ANY,
        Vec::<String>::new(),
        ALL,
        false,
    );
    let body = (rule, IN_ORDER, MOST as i32, true);
    let reply = bus.call_method(Some(name.as_str()), path, Some(SEARCH), "GetMatches", &body).await?;
    reply.body().deserialize()
}

/// The same for programs without that search, level by level.
async fn walk(bus: &Bus, top: &Object, files: bool) -> Vec<Object> {
    let (mut found, mut level, mut seen) = (Vec::new(), vec![top.clone()], 0);
    for _ in 0..DEEP {
        let below = join_all(level.iter().map(|object| children(bus, object))).await;
        let below: Vec<Object> = below.into_iter().flatten().flatten().take(WIDE - seen).collect();
        seen += below.len();
        let about = join_all(below.iter().map(|object| async move { (role(bus, object).await, states(bus, object).await) })).await;
        level = Vec::new();
        for (object, (role, states)) in below.into_iter().zip(about) {
            // What is not shown has nothing inside that is.
            if !states.is_ok_and(|states| roles::has(&states, roles::SHOWING)) {
                continue;
            }
            if role.is_ok_and(|role| roles::counts(role, files)) && found.len() < MOST {
                found.push(object.clone());
            }
            level.push(object);
        }
        if level.is_empty() || seen >= WIDE {
            break;
        }
    }
    found
}

/// The controls, and for each a number that stays the same when it moves.
async fn read(bus: &Bus, front: &Front, files: bool, double: bool) -> zbus::Result<(Vec<Control>, Vec<u64>)> {
    let Some((top, scale)) = window(bus, front).await? else {
        return Ok(Default::default());
    };
    let objects = match search(bus, &top, files).await {
        Ok(objects) => objects,
        Err(_) => walk(bus, &top, files).await,
    };
    let about = objects.iter().take(MOST).map(|object| async move {
        let (role, name, place) = futures::join!(role(bus, object), title(bus, object), place(bus, object));
        let role = role.ok()?;
        let states = if roles::may_be_text(role) { states(bus, object).await.ok()? } else { Vec::new() };
        let found = roles::Found { role, name: name.unwrap_or_default(), states, place: place.ok()? };
        let control = roles::control(found, scale, files, double)?;
        // Scrolled away, or a place that cannot be right.
        aim::contains(&front.bounds, aim::center(&control.bounds)).then_some((control, identity(object)))
    });
    Ok(join_all(about).await.into_iter().flatten().unzip())
}

fn identity((name, path): &Object) -> u64 {
    let mut hasher = DefaultHasher::new();
    (name, path.as_str()).hash(&mut hasher);
    hasher.finish() | 1
}
