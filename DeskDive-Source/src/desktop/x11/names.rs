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
use tokio::sync::oneshot;
use zbus::{Connection as Bus, OwnedObjectPath, Variant};

use super::{X11Desktop, windows::Front};
use crate::desktop::{
    Rect,
    aim::{self, Control},
    driver::Driver,
    listing, press, roles, shape,
    sight::{Part, Sight, Thing},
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
/// Nor do things that a page made clickable without a button or a link.
const LOOSELY: Duration = Duration::from_millis(200);
const LOOSE: usize = 300;
/// Larger ones than this part of the window are the layout of the page.
const LAYOUT: i64 = 6;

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
    asked: Option<Asked>,
}

type Slider = (Rect, [f64; 3], u64);

/// A question for the thread that talks to the programs.
enum Asked {
    /// Which slider the arrow keys go to.
    Slider(oneshot::Sender<Option<Slider>>),
    /// Everything on the page, and what is at these places.
    Sight(Vec<(i32, i32)>, oneshot::Sender<Option<Sight>>),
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
    asked: None,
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

/// No answer in time is no answer.
async fn ask<T>(limit: Duration, question: impl FnOnce(oneshot::Sender<Option<T>>) -> Asked) -> Option<T> {
    let (answer, heard) = oneshot::channel();
    board().asked = Some(question(answer));
    WAKE.notify_one();
    tokio::time::timeout(limit, heard).await.ok()?.ok()?
}

/// The slider that the arrow keys go to right now.
pub(super) async fn slider_in_use() -> Option<Slider> {
    ask(Duration::from_millis(400), Asked::Slider).await
}

/// The window in front with everything that can be read in it, for a question to the person.
pub(super) async fn sight(points: Vec<(i32, i32)>) -> Option<Sight> {
    let start = std::time::Instant::now();
    let sight = ask(PATIENCE * 2, |answer| Asked::Sight(points, answer)).await;
    crate::diary::note(match &sight {
        Some(sight) => format!("Read {} things in the window in front in {} ms, for the question to the user.", sight.parts.len(), start.elapsed().as_millis()),
        None => "The words in the window in front cannot be read, so for the question to the user its picture counts.".into(),
    });
    sight
}

fn work(desktop: &X11Desktop) {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    let mut reader = Reader::default();
    loop {
        let turn = {
            let mut board = board();
            while board.wanted == board.done && board.press.is_none() && board.asked.is_none() {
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
            if let Some(asked) = board.asked.take() {
                let window = board.window;
                drop(board);
                let front = desktop.front().filter(|front| !front.private());
                match (asked, front, &runtime) {
                    (Asked::Slider(answer), Some(front), Ok(runtime)) if front.window == window => {
                        let _ = answer.send(runtime.block_on(reader.slider()));
                    }
                    (Asked::Sight(points, answer), Some(front), Ok(runtime)) if !answer.is_closed() => {
                        let sight = runtime.block_on(reader.sight(&front, &points, |point| desktop.in_front_at(point)));
                        let same = desktop.front().is_some_and(|now| now.window == front.window);
                        let _ = answer.send(sight.filter(|_| same));
                    }
                    // Dropped: that is a no.
                    _ => {}
                }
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
            listing::drops(found.drops);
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
    /// The sliders of the newest reading, and how many pixels one unit is there.
    sliders: HashMap<u64, (Object, f64)>,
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

    /// The one of the known sliders that has the keyboard.
    async fn slider(&self) -> Option<Slider> {
        let bus = self.bus.as_ref()?;
        let look = join_all(self.sliders.iter().map(|(id, (object, scale))| async move {
            let (states, place, range) = futures::join!(states(bus, object), place(bus, object), range(bus, object));
            let held = states.is_ok_and(|states| roles::has(&states, roles::FOCUSED) && roles::has(&states, roles::SHOWING));
            Some((roles::bounds(place.ok()?, *scale)?, range?, *id)).filter(|_| held)
        }));
        let mut found = tokio::time::timeout(PATIENCE / 3, look).await.ok()?.into_iter().flatten();
        // Two at once: the program does not tell the truth about one of them.
        found.next().filter(|_| found.next().is_none())
    }

    /// None when something may be missing in it. Then the picture has to be the same.
    async fn sight(&mut self, front: &Front, points: &[(i32, i32)], seen: impl Fn((i32, i32)) -> bool) -> Option<Sight> {
        let taken = tokio::time::Instant::now();
        let known = self.find(front).await;
        let bus = self.bus.as_ref()?;
        if !known.whole {
            return None;
        }
        // What is written or chosen. A list that does not tell what it is set to leaves a gap.
        let written = join_all(known.fields.iter().map(|(index, object, chosen)| async move {
            let text = text(bus, object).await.ok().filter(|text| !chosen || !text.trim().is_empty())?;
            let mut hasher = DefaultHasher::new();
            text.hash(&mut hasher);
            Some((*index, hasher.finish() | 1))
        }));
        let written: Option<HashMap<usize, u64>> = tokio::time::timeout(PATIENCE / 2, written).await.ok()?.into_iter().collect();
        let written = written?;
        let mut parts: Vec<Part> = known
            .controls
            .iter()
            .zip(&known.kinds)
            .zip(&known.states)
            .enumerate()
            .map(|(index, ((control, kind), on))| Part {
                kind: *kind as i32,
                words: control.name.clone(),
                value: written.get(&index).copied().unwrap_or_default(),
                on: on.map(i32::from),
                level: known.levels.get(&index).copied(),
                at: (control.bounds.x, control.bounds.y),
            })
            .collect();
        let long: HashMap<usize, &String> = known.drops.long.iter().map(|(index, text)| (*index, text)).collect();
        parts.extend(known.texts.iter().enumerate().map(|(index, (words, at))| Part {
            kind: roles::WORDS as i32,
            words: long.get(&index).map_or(words, |long| long).clone(),
            at: (at.x, at.y),
            ..Part::default()
        }));
        let thing = |control: &Control| {
            let index = known.controls.iter().position(|one| std::ptr::eq(one, control));
            Thing::of(control, index.and_then(|index| known.ids.get(index)).copied().unwrap_or_default())
        };
        let keyboard = known.keyboard.and_then(|index| known.controls.get(index)).map(thing);
        if points.is_empty() && keyboard.is_none() {
            return None;
        }
        let under = points.iter().map(|point| aim::on_top(*point, &known.controls).filter(|_| seen(*point)).map(thing)).collect();
        Some(Sight { window: front.window.into(), taken, parts, under, keyboard })
    }

    async fn look(&mut self, front: &Front) -> Known {
        let mut found = self.find(front).await;
        if roles::browser(&front.class) && self.awake.insert(front.window) {
            listing::waking(true);
            found = self.grown(found, front).await;
        }
        press::read(found.able.keys().copied().collect());
        self.able = std::mem::take(&mut found.able);
        self.sliders = std::mem::take(&mut found.sliders);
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

/// What a slider is set to, its least and its most.
async fn range(bus: &Bus, object: &Object) -> Option<[f64; 3]> {
    let (now, least, most) =
        futures::join!(number(bus, object, "CurrentValue"), number(bus, object, "MinimumValue"), number(bus, object, "MaximumValue"));
    let range = [now?, least?, most?];
    (range.iter().all(|n| n.is_finite()) && range[1] < range[2]).then_some(range)
}

/// Rows, tiles and signs that a page made clickable without a button or a link.
async fn loose(bus: &Bus, sheets: &[Sheet], front: &Front) -> Vec<(Control, u64)> {
    let found = join_all(sheets.iter().map(|sheet| async move {
        (search(bus, &sheet.page, roles::roles(roles::LOOSE)).await.unwrap_or_default(), sheet.scale)
    }))
    .await;
    let mut seen = HashSet::new();
    let objects: Vec<(Object, f64)> = found
        .into_iter()
        .flat_map(|(objects, by)| objects.into_iter().map(move |object| (object, by)))
        .filter(|(object, _)| seen.insert(object.clone()))
        .take(LOOSE)
        .collect();
    let whole = i64::from(front.bounds.width) * i64::from(front.bounds.height);
    let all = join_all(objects.iter().map(|(object, by)| async move {
        if !roles::made_to_click(&action(bus, object).await.ok()?) {
            return None;
        }
        let (name, place) = futures::join!(title(bus, object), place(bus, object));
        let bounds = roles::bounds(place.ok()?, *by)?;
        let fits = i64::from(bounds.width) * i64::from(bounds.height) * LAYOUT < whole && aim::contains(&front.bounds, aim::center(&bounds));
        let name = name.unwrap_or_default().chars().take(120).collect();
        fits.then(|| (Control { opens: false, tick: false, text: false, name, bounds }, identity(object)))
    }))
    .await;
    all.into_iter().flatten().collect()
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
async fn words(bus: &Bus, top: &Object, sheets: &[Sheet], front: &Front, scale: f64) -> Vec<(listing::Words, Option<String>)> {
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
        let (inside, name) = (inside.unwrap_or_default(), name.unwrap_or_default());
        let (words, long) = match roles::words(&inside) {
            words if words.is_empty() => (roles::words(&name), roles::paragraph(&name)),
            words => (words, roles::paragraph(&inside)),
        };
        let (x, y, width, height) = place.ok()?;
        let pixels = |value: i32| (f64::from(value) * by).round() as i32;
        let bounds = Rect { x: pixels(x), y: pixels(y), width: pixels(width).max(0) as u32, height: pixels(height).max(0) as u32 };
        let fits = width > 1 && height > 1 && aim::contains(&front.bounds, aim::center(&bounds));
        (fits && !words.is_empty()).then_some((role.ok()? == roles::WORDS, ((words, bounds), long)))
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
    drops: listing::Drops,
    /// What each control is, as the service calls it.
    kinds: Vec<u32>,
    /// The controls with a text of their own, and whether that is chosen from a list.
    fields: Vec<(usize, Object, bool)>,
    /// Where the sliders stand, by their place among the controls.
    levels: HashMap<usize, f64>,
    sliders: HashMap<u64, (Object, f64)>,
    /// The control that has the keyboard.
    keyboard: Option<usize>,
    /// Nothing was left out for being too much or too slow.
    whole: bool,
}

impl Known {
    fn add(&mut self, control: Control, id: u64, kind: u32, on: Option<bool>) -> usize {
        self.controls.push(control);
        self.ids.push(id);
        self.kinds.push(kind);
        self.states.push(on);
        self.controls.len() - 1
    }
}

/// One thing that the service found.
enum Item<'a> {
    Control { control: Control, object: &'a Object, role: u32, states: Vec<u32> },
    Slider { bounds: Rect, name: String, range: [f64; 3], object: &'a Object, scale: f64, held: bool },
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
        let (role, name) = (role.ok()?, name.unwrap_or_default());
        // Scrolled away, or a place that cannot be right.
        let seen = |bounds: &Rect| aim::contains(&front.bounds, aim::center(bounds));
        if role == roles::SLIDER {
            let (states, range) = futures::join!(states(bus, object), range(bus, object));
            let bounds = roles::bounds(place.ok()?, *scale).filter(seen)?;
            let held = roles::has(&states.ok()?, roles::FOCUSED);
            return Some(Item::Slider { bounds, name, range: range?, object, scale: *scale, held });
        }
        let states = if roles::may_be_locked(role) { states(bus, object).await.ok()? } else { Vec::new() };
        let found = roles::Found { role, name, states: states.clone(), place: place.ok()? };
        let control = roles::control(found, *scale, files, double).filter(|control| seen(&control.bounds))?;
        Some(Item::Control { control, object, role, states })
    });
    let mut known = Known { whole: objects.len() < MOST, ..Known::default() };
    let mut address = None;
    let (mut sliders, mut boxes, mut told) = (Vec::new(), Vec::new(), 0);
    for item in join_all(about).await.into_iter().flatten() {
        let (control, object, role, states) = match item {
            Item::Control { control, object, role, states } => (control, object, role, states),
            Item::Slider { bounds, name, range, object, scale, held } => {
                sliders.push((bounds, name, range, object, scale, held));
                continue;
            }
        };
        let id = identity(object);
        if roles::pressable(role) {
            known.able.insert(id, object.clone());
        }
        if address.is_none() && roles::address(role, &control.bounds, &front.bounds) {
            address = Some(object);
        }
        if roles::picked(role, &states) {
            known.drops.picked.push(control.bounds);
        }
        if roles::may_be_locked(role) {
            told += 1;
            if !roles::has(&states, roles::SENSITIVE) {
                known.drops.locked.push(control.bounds);
            }
        }
        let (field, unnamed) = (control.text || roles::chosen(role), control.tick && control.name.trim().is_empty());
        let index = known.add(control, id, role, roles::on(role, &states));
        if field {
            known.fields.push((index, object.clone(), roles::chosen(role)));
        }
        if unnamed {
            boxes.push(index);
        }
        if roles::has(&states, roles::FOCUSED) {
            known.keyboard = Some(index);
        }
    }
    // Some programs never say what works. Then nothing is known about it.
    if known.drops.locked.len() * 2 > told {
        known.drops.locked.clear();
    }
    if !listing::on() {
        known.whole = false;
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
    match tokio::time::timeout(EXTRA, extra).await {
        Ok((texts, page, site)) => {
            known.whole &= texts.len() < TEXTS;
            for (index, (words, long)) in texts.into_iter().enumerate() {
                known.texts.push(words);
                known.drops.long.extend(long.map(|long| (index, long)));
            }
            (known.page, known.site) = (page, site);
        }
        Err(_) => known.whole = false,
    }
    for index in boxes {
        known.controls[index].name = format!("box: {}", shape::beside(&known.controls[index].bounds, &known.texts));
    }
    if !sheets.is_empty() {
        let found = tokio::time::timeout(LOOSELY, loose(bus, &sheets, front)).await.unwrap_or_default();
        for (control, id) in shape::made_clickable(&known.controls, found, &known.texts) {
            if known.controls.len() < MOST {
                known.add(control, id, 0, None);
            }
        }
    }
    for (bounds, name, range, object, scale, held) in sliders {
        if let Some(control) = shape::slider(&bounds, &name, range, &known.texts) {
            let id = identity(object);
            let index = known.add(control, id, roles::SLIDER, None);
            known.levels.insert(index, range[0]);
            known.sliders.insert(id, (object.clone(), scale));
            if held {
                known.keyboard = Some(index);
            }
        }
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
