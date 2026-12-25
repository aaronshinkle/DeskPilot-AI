//! Reads the names and places of the controls in the front window, for `desktop::aim` and
//! `desktop::listing`, from the accessibility service that every Linux desktop has (AT-SPI).
//! It runs on its own thread while the model looks at the picture, like `win32::controls`.

use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicU8, Ordering},
        mpsc,
    },
    time::Duration,
};

use futures::future::join_all;
use zbus::{Connection as Bus, OwnedObjectPath, Variant};

use super::{X11Desktop, windows::Front};
use crate::desktop::{
    Rect,
    aim::{self, Control},
    listing, press, roles,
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
const ACTION: &str = "org.a11y.atspi.Action";
const SEARCH: &str = "org.a11y.atspi.Collection";
const TEXT: &str = "org.a11y.atspi.Text";
const VALUE: &str = "org.a11y.atspi.Value";

/// Words only explain the controls. They never hold up the list for longer than this.
const TEXTS: usize = 400;
const EXTRA: Duration = Duration::from_millis(350);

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
    press: Option<Press>,
}

/// One wish to press a control, for the thread that talks to the programs.
struct Press {
    id: u64,
    state: Arc<AtomicU8>,
    answer: mpsc::Sender<bool>,
}

const WAITING: u8 = 0;
const SENT: u8 = 1;
const GIVEN_UP: u8 = 2;

static BOARD: Mutex<Board> = Mutex::new(Board {
    wanted: 0,
    done: 0,
    window: 0,
    controls: Vec::new(),
    press: None,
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

/// Presses this control without the mouse. False: nothing was pressed, and the mouse may do it. Once the
/// program was asked, it counts as pressed whatever it answers, so that nothing is pressed twice.
pub(super) fn press(id: u64) -> bool {
    let state = Arc::new(AtomicU8::new(WAITING));
    let (answer, heard) = mpsc::channel();
    board().press = Some(Press { id, state: state.clone(), answer });
    WAKE.notify_one();
    match heard.recv_timeout(PATIENCE * 2) {
        Ok(pressed) => pressed,
        Err(_) => state.compare_exchange(WAITING, GIVEN_UP, Ordering::AcqRel, Ordering::Acquire).is_err(),
    }
}

fn work(desktop: &X11Desktop) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    let mut reader = Reader::default();
    loop {
        let turn = {
            let mut board = board();
            while board.wanted == board.done && board.press.is_none() {
                board = WAKE.wait(board).unwrap_or_else(|p| p.into_inner());
            }
            if let Some(press) = board.press.take() {
                let window = board.window;
                drop(board);
                // Only in the window that the list was read from.
                let same = desktop.front().is_some_and(|front| front.window == window);
                let done = same && runtime.as_ref().is_ok_and(|runtime| runtime.block_on(reader.press(&press)));
                let _ = press.answer.send(done);
                continue;
            }
            board.wanted
        };
        let front = desktop.front();
        let found = match (&runtime, &front) {
            // The names in a password manager are nobody's business, like its picture.
            (Ok(runtime), Some(front)) if !front.private() => runtime.block_on(reader.look(front)),
            _ => Default::default(),
        };
        let mut board = board();
        board.done = turn;
        board.window = front.map_or(0, |front| front.window);
        if board.wanted == turn {
            crate::desktop::site::at(found.site);
            listing::page(found.page);
            listing::read_with(&found.controls, &found.ids, &found.states, &found.texts);
        }
        board.controls = found.controls;
        drop(board);
        listing::waking(false);
        // Only pictures and clicks ask, so a short rest is enough. A click may be waiting for the next list.
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[derive(Default)]
struct Reader {
    bus: Option<Bus>,
    /// The reason was told already.
    told: bool,
    /// Programs for which it was told that they name nothing.
    silent: HashSet<String>,
    /// Whether files open with a double click, by the class of the window.
    double: HashMap<String, bool>,
    /// What can be pressed, by the newest reading.
    able: HashMap<u64, Object>,
    /// Browsers that were waited for already.
    awake: HashSet<u32>,
}

impl Reader {
    async fn press(&self, wish: &Press) -> bool {
        let (Some(bus), Some(object)) = (&self.bus, self.able.get(&wish.id)) else {
            return false;
        };
        let ready = async {
            let (states, name) = futures::join!(states(bus, object), action(bus, object));
            states.is_ok_and(|states| roles::has(&states, roles::SHOWING) && roles::has(&states, roles::SENSITIVE))
                && name.is_ok_and(|name| press::is_press(&name))
        };
        if !tokio::time::timeout(PATIENCE, ready).await.unwrap_or(false)
            || wish.state.compare_exchange(WAITING, SENT, Ordering::AcqRel, Ordering::Acquire).is_err()
        {
            return false;
        }
        let (name, path) = object;
        let answer = bus.call_method(Some(name.as_str()), path, Some(ACTION), "DoAction", &0i32).await;
        // A clear no is the only answer after which the mouse may still click.
        !answer.is_ok_and(|reply| reply.body().deserialize::<bool>().is_ok_and(|done| !done))
    }

    async fn look(&mut self, front: &Front) -> Known {
        let mut found = self.find(front).await;
        if roles::browser(&front.class) && self.awake.insert(front.window) {
            listing::waking(true);
            found = self.grown(found, front).await;
        }
        press::read(found.able.keys().copied().collect());
        self.able = std::mem::take(&mut found.able);
        found
    }

    /// A browser names the things on a page only after somebody has asked. Reads again until the
    /// list has grown and stopped growing, or does not grow at all.
    async fn grown(&mut self, mut list: Known, front: &Front) -> Known {
        let (start, mut grew) = (std::time::Instant::now(), false);
        while start.elapsed() < Duration::from_millis(if grew { 1300 } else { 800 }) {
            tokio::time::sleep(Duration::from_millis(150)).await;
            let next = self.find(front).await;
            let more = next.controls.len() > list.controls.len();
            if !more && grew {
                return next;
            }
            grew |= more;
            list = next;
        }
        list
    }

    async fn find(&mut self, front: &Front) -> Known {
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
            Ok(Ok(found)) => {
                if let Err(why) = &found
                    && self.silent.insert(front.class.clone())
                {
                    crate::diary::note(format!("No names of buttons from {:?}: {why}", front.class));
                }
                found.unwrap_or_default()
            }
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

/// The first thing it can do, in the word that is not translated.
async fn action(bus: &Bus, (name, path): &Object) -> zbus::Result<String> {
    let reply = bus.call_method(Some(name.as_str()), path, Some(ACTION), "GetName", &0i32).await?;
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
async fn window(bus: &Bus, front: &Front) -> zbus::Result<Option<(Object, f64)>> {
    let root = (LIST.to_owned(), OwnedObjectPath::try_from(ROOT)?);
    let programs = children(bus, &root).await?;
    let owners = join_all(programs.iter().map(|(name, _)| process(bus, name))).await;
    let same = |owner: &Option<u32>| owner.is_some() && *owner == front.process;
    // A program in a sandbox has another number inside than outside. Then its title must do.
    let sure = owners.iter().any(same);
    let candidates = programs.iter().zip(&owners).filter(|(_, owner)| !sure || same(owner)).map(|(p, _)| p);
    let windows = join_all(candidates.map(|program| children(bus, program))).await;
    let windows: Vec<Object> = windows.into_iter().flatten().flatten().take(200).collect();
    let mut best: Option<(u8, Object, f64)> = None;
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

/// Everything of these kinds that is on the screen, asked for at once.
async fn search(bus: &Bus, (name, path): &Object, wanted: Vec<i32>) -> zbus::Result<Vec<Object>> {
    const ALL: i32 = 1;
    const ANY: i32 = 2;
    const IN_ORDER: u32 = 1;
    let nothing: HashMap<String, String> = HashMap::new();
    let rule = (
        roles::states(&[roles::SHOWING]),
        ALL,
        nothing,
        ALL,
        wanted,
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

/// What is on the web pages in this window, and how many pixels one unit is there. Firefox leaves
/// it out when it is asked for the whole window, and Chrome counts differently on a page.
async fn pages(bus: &Bus, top: &Object, window: Rect, scale: f64) -> (Vec<(Object, f64)>, Vec<Sheet>) {
    let (mut found, mut known, mut level) = (Vec::new(), HashSet::new(), vec![top.clone()]);
    let mut sheets = Vec::new();
    // A page can hold others.
    for _ in 0..3 {
        let inside = join_all(level.iter().map(|object| search(bus, object, roles::roles(roles::PAGES)))).await;
        level = inside.into_iter().flatten().flatten().filter(|page| known.insert(page.clone())).take(20).collect();
        if level.is_empty() {
            break;
        }
        let about = join_all(level.iter().map(|page| async move {
            futures::join!(place(bus, page), search(bus, page, roles::wanted(false)))
        }))
        .await;
        for (page, (place, objects)) in level.iter().zip(about) {
            let by = place.as_ref().map_or(1.0, |place| roles::page_scale(*place, window, scale));
            if let Ok(place) = place {
                sheets.push(Sheet { page: page.clone(), place, scale: by });
            }
            found.extend(objects.into_iter().flatten().map(|object| (object, by)));
        }
    }
    (found, sheets)
}

/// A web page: where it is seen, and how many pixels one of its units is.
struct Sheet {
    page: Object,
    place: Place,
    scale: f64,
}

/// What stands in a field or a paragraph.
async fn text(bus: &Bus, (name, path): &Object) -> zbus::Result<String> {
    // All of it: Firefox gives nothing when it is asked for more letters than there are.
    let reply = bus.call_method(Some(name.as_str()), path, Some(TEXT), "GetText", &(0i32, -1i32)).await?;
    reply.body().deserialize()
}

async fn number(bus: &Bus, (name, path): &Object, what: &str) -> Option<f64> {
    let reply = bus
        .call_method(Some(name.as_str()), path, Some("org.freedesktop.DBus.Properties"), "Get", &(VALUE, what))
        .await
        .ok()?;
    f64::try_from(reply.body().deserialize::<zbus::OwnedVariant>().ok()?).ok()
}

/// Where the largest page is scrolled to. Its first part is as long as all of it, also where that is
/// not seen.
async fn page_part(bus: &Bus, sheets: &[Sheet]) -> Option<(f64, f64)> {
    let sheet = sheets.iter().max_by_key(|sheet| i64::from(sheet.place.2) * i64::from(sheet.place.3))?;
    let inside = children(bus, &sheet.page).await.ok()?;
    let places = join_all(inside.iter().take(40).map(|part| place(bus, part))).await;
    let (mut top, mut end) = (i32::MAX, i32::MIN);
    for (_, y, _, height) in places.into_iter().flatten().filter(|(_, _, width, height)| *width > 1 && *height > 1) {
        top = top.min(y);
        end = end.max(y.saturating_add(height));
    }
    let (_, y, _, height) = sheet.place;
    (top < end).then(|| roles::part((y, height), (top.min(y), end.max(y + height) - top.min(y))))?
}

/// The same for other programs, from the longest scroll bar that stands upright.
async fn bar_part(bus: &Bus, top: &Object) -> Option<(f64, f64)> {
    let bars = search(bus, top, roles::roles([roles::SCROLL_BAR])).await.ok()?;
    let about = join_all(bars.iter().take(12).map(|bar| async move {
        let (states, place) = futures::join!(states(bus, bar), place(bus, bar));
        let place = place.ok().filter(|_| states.is_ok_and(|states| roles::has(&states, roles::VERTICAL)))?;
        Some((place.3, bar))
    }))
    .await;
    let (height, bar) = about.into_iter().flatten().max_by_key(|(height, _)| *height)?;
    let (now, least, most) = futures::join!(number(bus, bar, "CurrentValue"), number(bus, bar, "MinimumValue"), number(bus, bar, "MaximumValue"));
    let (now, hidden) = (now? - least?, most? - least?);
    // GTK counts in pixels. A program that counts in lines or in parts of one says nothing usable.
    (hidden >= 40.0 && hidden < 1e7).then(|| roles::part((now as i32, height), (0, hidden as i32 + height)))?
}

/// The words between the controls, and nothing at all when the program is too slow for it: half of
/// them would look as if a click had changed the page.
async fn words(bus: &Bus, top: &Object, sheets: &[Sheet], front: &Front, scale: f64) -> Vec<listing::Words> {
    let wanted = roles::roles(roles::PARTS);
    let places: Vec<(&Object, f64)> = if sheets.is_empty() {
        vec![(top, scale)]
    } else {
        sheets.iter().map(|sheet| (&sheet.page, sheet.scale)).collect()
    };
    let found = join_all(places.iter().map(|(object, by)| {
        let wanted = wanted.clone();
        async move { (search(bus, object, wanted).await.unwrap_or_default(), *by) }
    }))
    .await;
    let mut seen = HashSet::new();
    let objects: Vec<(Object, f64)> = found
        .into_iter()
        .flat_map(|(objects, by)| objects.into_iter().map(move |object| (object, by)))
        .filter(|(object, _)| seen.insert(object.clone()))
        .take(TEXTS)
        .collect();
    let all = join_all(objects.iter().map(|(object, by)| async move {
        let (role, place, name, inside) =
            futures::join!(role(bus, object), place(bus, object), title(bus, object), text(bus, object));
        let inside = inside.map(|text| roles::words(&text)).unwrap_or_default();
        let words = if inside.is_empty() { roles::words(&name.unwrap_or_default()) } else { inside };
        let (x, y, width, height) = place.ok()?;
        let pixels = |value: i32| (f64::from(value) * by).round() as i32;
        let bounds = Rect { x: pixels(x), y: pixels(y), width: pixels(width).max(0) as u32, height: pixels(height).max(0) as u32 };
        let fits = width > 1 && height > 1 && aim::contains(&front.bounds, aim::center(&bounds));
        (fits && !words.is_empty()).then_some((role.ok()? == roles::WORDS, (words, bounds)))
    }))
    .await;
    let all: Vec<_> = all.into_iter().flatten().collect();
    // Chrome gives the pieces and the paragraphs around them. The pieces are enough.
    let pieces = all.iter().filter(|(piece, _)| *piece).count() * 2 > all.len();
    all.into_iter().filter(|(piece, _)| *piece || !pieces).map(|(_, words)| words).collect()
}

/// What a window holds.
#[derive(Default)]
struct Known {
    controls: Vec<Control>,
    /// For each a number that stays the same when it moves.
    ids: Vec<u64>,
    states: Vec<Option<bool>>,
    /// What can be pressed.
    able: HashMap<u64, Object>,
    texts: Vec<listing::Words>,
    page: Option<(f64, f64)>,
    site: Option<String>,
}

type Read = Result<Known, &'static str>;

/// What is known about the window, or why nothing is.
async fn read(bus: &Bus, front: &Front, files: bool, double: bool) -> zbus::Result<Read> {
    let Some((top, scale)) = window(bus, front).await? else {
        return Ok(Err("it does not report this window, or its places do not fit the screen."));
    };
    let mut sheets = Vec::new();
    let objects = match search(bus, &top, roles::wanted(files)).await {
        Ok(objects) => {
            let (pages, found) = pages(bus, &top, front.bounds, scale).await;
            sheets = found;
            let on_page: HashSet<&Object> = pages.iter().map(|(object, _)| object).collect();
            let own = objects.into_iter().filter(|object| !on_page.contains(object)).map(|object| (object, scale));
            let mut all: Vec<_> = own.collect();
            let mut seen = HashSet::new();
            all.extend(pages.iter().filter(|(object, _)| seen.insert(object)).cloned());
            all
        }
        Err(_) => walk(bus, &top, files).await.into_iter().map(|object| (object, scale)).collect(),
    };
    if objects.is_empty() {
        return Ok(Err("it lists none. Chrome and its relatives only do when DeskPilot started them, so close every window of it and let DeskPilot open it."));
    }
    let about = objects.iter().take(MOST).map(|(object, scale)| async move {
        let (role, name, place) = futures::join!(role(bus, object), title(bus, object), place(bus, object));
        let role = role.ok()?;
        let look = roles::may_be_text(role) || roles::may_be_on(role);
        let states = if look { states(bus, object).await.ok()? } else { Vec::new() };
        let on = roles::on(role, &states);
        let found = roles::Found { role, name: name.unwrap_or_default(), states, place: place.ok()? };
        let control = roles::control(found, *scale, files, double)?;
        // Scrolled away, or a place that cannot be right.
        aim::contains(&front.bounds, aim::center(&control.bounds)).then_some((control, object, role, on))
    });
    let mut known = Known::default();
    let mut address = None;
    for (control, object, role, on) in join_all(about).await.into_iter().flatten() {
        let id = identity(object);
        if roles::pressable(role) {
            known.able.insert(id, object.clone());
        }
        if address.is_none() && roles::address(role, &control.bounds, &front.bounds) {
            address = Some(object);
        }
        known.controls.push(control);
        known.ids.push(id);
        known.states.push(on);
    }
    if !listing::on() {
        return Ok(Ok(known));
    }
    let extra = async {
        futures::join!(
            words(bus, &top, &sheets, front, scale),
            async { if sheets.is_empty() { bar_part(bus, &top).await } else { page_part(bus, &sheets).await } },
            async {
                let address = address.filter(|_| roles::browser(&front.class))?;
                crate::desktop::site::host(&text(bus, address).await.ok()?)
            },
        )
    };
    if let Ok((texts, page, site)) = tokio::time::timeout(EXTRA, extra).await {
        (known.texts, known.page, known.site) = (texts, page, site);
    }
    Ok(Ok(known))
}

fn identity((name, path): &Object) -> u64 {
    let mut hasher = DefaultHasher::new();
    (name, path.as_str()).hash(&mut hasher);
    hasher.finish() | 1
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By hand: open a window, bring it to the front, and run
    /// `DESKPILOT_TRY_NAMES="AAA,Reload" cargo test --lib a_real_window -- --ignored --nocapture`.
    /// It only reads. Every name must be found once, and its place is printed.
    #[test]
    #[ignore = "needs a real X11 screen with a window in front"]
    fn a_real_window_names_its_buttons() {
        let wanted = std::env::var("DESKPILOT_TRY_NAMES").expect("names, with commas");
        let desktop = X11Desktop::new().unwrap();
        let front = desktop.front().expect("a window in front");
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        listing::set_on(true);
        let mut reader = Reader::default();
        let mut found = runtime.block_on(reader.look(&front));
        for _ in 0..2 {
            let start = std::time::Instant::now();
            found = runtime.block_on(reader.look(&front));
            println!("read in {:?}", start.elapsed());
        }
        let Known { controls, ids, states, texts, page, site, .. } = found;
        println!("{}: {} controls, {} words, page {page:?}, site {site:?}", front.class, controls.len(), texts.len());
        println!("{} on, {} off", states.iter().filter(|s| **s == Some(true)).count(), states.iter().filter(|s| **s == Some(false)).count());
        for (words, at) in texts.iter().take(12) {
            println!("  {words:?} {at:?}");
        }
        assert_eq!((controls.len(), controls.len()), (ids.len(), states.len()));
        for name in wanted.split(',').filter(|name| !name.is_empty()) {
            let places: Vec<_> = controls.iter().filter(|c| c.name.starts_with(name)).map(|c| c.bounds).collect();
            println!("{name}: {places:?}");
            assert_eq!(places.len(), 1, "{name}");
        }
    }

    /// By hand, on a hidden desktop: presses the named controls of the window in front, one by one.
    /// `DESKPILOT_TRY_PRESS="7,=" cargo test --lib a_real_control -- --ignored --nocapture`.
    /// Prints whether each was pressed, and the title of the window afterwards.
    #[test]
    #[ignore = "needs a hidden X11 desktop with a window in front, and presses its buttons"]
    fn a_real_control_is_pressed_without_the_mouse() {
        let wanted = std::env::var("DESKPILOT_TRY_PRESS").expect("names, with commas");
        assert_ne!(std::env::var("DISPLAY").unwrap(), ":0", "never on the person's own screen");
        listing::set_on(true);
        let desktop = X11Desktop::new().unwrap();
        for name in wanted.split(',') {
            look(&desktop);
            let until = std::time::Instant::now() + PATIENCE * 3;
            while !ready() && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            let id = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(listing::only(name))
                .map(|(id, _)| id);
            // As after a click that did nothing.
            let armed = press::missed(id) && press::arm(id);
            let start = std::time::Instant::now();
            let pressed = press::take().is_some_and(super::press);
            let took = start.elapsed();
            std::thread::sleep(Duration::from_millis(500));
            let title = desktop.front().map(|front| front.title);
            println!("{name}: listed {}, armed {armed}, pressed {pressed} in {took:?}, then {title:?}", id.is_some());
        }
    }
}
