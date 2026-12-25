//! Finds an installed Linux program by the name people use, such as "Firefox" or "Calculator".
//! `gtk-launch` only knows the names of the files that describe them.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Program {
    /// Name of its file without ".desktop". `gtk-launch` starts it by this.
    pub id: String,
    pub name: String,
    generic: String,
    /// First word of its command, without folders.
    command: String,
    /// Its whole command, without the places for files.
    line: Vec<String>,
    hidden: bool,
}

/// What a ".desktop" file says. None for what is no program or was taken away.
fn describe(id: &str, text: &str) -> Option<Program> {
    let mut program = Program { id: id.into(), ..Program::default() };
    let mut inside = false;
    let mut application = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| inside) else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Type" => application = value == "Application",
            "Name" => program.name = value.into(),
            "GenericName" => program.generic = value.into(),
            "Exec" => {
                let first = value.split_whitespace().next().unwrap_or_default().trim_matches('"');
                program.command = first.rsplit('/').next().unwrap_or_default().into();
                // Quoted parts with blanks are rare. Such a program is started in the usual way.
                if !value.contains(['"', '\'', '\\', '`', '$']) {
                    let words = value.split_whitespace().filter(|word| !word.starts_with('%'));
                    program.line = words.map(str::to_owned).collect();
                }
            }
            "NoDisplay" => program.hidden |= value == "true",
            "Hidden" if value == "true" => return None,
            _ => {}
        }
    }
    (application && !program.name.is_empty()).then_some(program)
}

/// Chrome and its relatives name what is on their pages only when they were started with this.
const NAMES: &str = "--force-renderer-accessibility";

impl Program {
    /// The command that starts this browser so that it names its buttons. None for all others.
    pub(crate) fn naming(&self) -> Option<Vec<String>> {
        let relatives = ["google-chrome", "chromium", "brave-browser", "microsoft-edge", "vivaldi"];
        let ours = relatives.iter().any(|name| {
            self.command.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        });
        let mut line = self.line.clone();
        // `setsid` says nothing when a program is not there any more.
        if !ours || line.first().is_none_or(|program| !there(program)) {
            return None;
        }
        if !line.iter().any(|word| word == NAMES) {
            line.insert(1, NAMES.into());
        }
        Some(line)
    }
}

fn there(program: &str) -> bool {
    // The tests know programs that this computer may not have.
    if cfg!(test) || program.contains('/') {
        return cfg!(test) || std::path::Path::new(program).is_file();
    }
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|dir| dir.join(program).is_file())
}

/// The folders with program descriptions, the person's own first.
fn folders(home: Option<PathBuf>, own: Option<PathBuf>, shared: Option<String>) -> Vec<PathBuf> {
    let own = own.or_else(|| home.as_ref().map(|home| home.join(".local/share")));
    let shared = shared.filter(|list| !list.is_empty());
    let shared = shared.unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut all: Vec<PathBuf> = own.into_iter().collect();
    all.extend(shared.split(':').filter(|part| !part.is_empty()).map(PathBuf::from));
    all.extend(home.map(|home| home.join(".local/share/flatpak/exports/share")));
    all.extend(["/var/lib/flatpak/exports/share", "/var/lib/snapd/desktop"].map(PathBuf::from));
    let mut seen = Vec::new();
    for folder in all {
        let folder = folder.join("applications");
        if !seen.contains(&folder) {
            seen.push(folder);
        }
    }
    seen
}

fn read(folders: &[PathBuf]) -> Vec<Program> {
    fn collect(folder: &Path, prefix: &str, deep: u8, all: &mut Vec<Program>) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
            if path.is_dir() {
                if deep > 0 {
                    collect(&path, &format!("{prefix}{name}-"), deep - 1, all);
                }
            } else if let Some(id) = name.strip_suffix(".desktop") {
                let id = format!("{prefix}{id}");
                // The first folder wins, also when it hides a program of a later one.
                if !all.iter().any(|other| other.id == id)
                    && let Ok(text) = std::fs::read_to_string(&path)
                    && let Some(program) = describe(&id, &text)
                {
                    all.push(program);
                }
            }
        }
    }
    let mut all = Vec::new();
    for folder in folders {
        collect(folder, "", 2, &mut all);
    }
    all
}

#[cfg(target_os = "linux")]
pub(crate) fn installed() -> Vec<Program> {
    let folder = |name| std::env::var_os(name).filter(|f| !f.is_empty()).map(PathBuf::from);
    read(&folders(folder("HOME"), folder("XDG_DATA_HOME"), std::env::var("XDG_DATA_DIRS").ok()))
}

/// The program that is meant, or a message for the model.
pub(crate) fn find<'a>(wanted: &str, all: &'a [Program]) -> Result<&'a Program, String> {
    let plain = |text: &str| text.trim().to_lowercase();
    let target = plain(wanted);
    let target = target.strip_suffix(".desktop").unwrap_or(&target);
    if target.is_empty() {
        return Err("Name the program to open.".into());
    }
    if let Some(exact) = all.iter().find(|p| plain(&p.id) == target) {
        return Ok(exact);
    }
    let shown = || all.iter().filter(|p| !p.hidden);
    let last = |id: &str| plain(id.rsplit('.').next().unwrap_or(id));
    // From sure to vague. The shortest name is the plain one: "Firefox", not "Firefox Developer".
    let words = |text: &str| -> Vec<String> {
        plain(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
    };
    let asked = words(target);
    let part = |name: &str| {
        let name = words(name);
        !asked.is_empty() && asked.iter().all(|word| name.contains(word))
    };
    let ways: [&dyn Fn(&Program) -> bool; 5] = [
        &|p| plain(&p.name) == target,
        &|p| last(&p.id) == target || plain(&p.command) == target,
        &|p| plain(&p.generic) == target,
        &|p| part(&p.name),
        &|p| part(&p.generic),
    ];
    for way in ways {
        if let Some(found) = shown().filter(|p| way(p)).min_by_key(|p| p.name.chars().count()) {
            return Ok(found);
        }
    }
    let mut near: Vec<&str> = shown()
        .filter(|p| words(&p.name).iter().chain(&words(&p.generic)).any(|word| asked.contains(word)))
        .map(|p| p.name.as_str())
        .take(8)
        .collect();
    near.sort_unstable();
    near.dedup();
    let near = if near.is_empty() { String::new() } else { format!(" Similar ones are: {}.", near.join(", ")) };
    Err(format!("No installed program is called {wanted:?}.{near} If you know it as a website, open that. Otherwise do not search for it in menus, browsers or other windows: tell the user it is not there, ask what was meant and end with NEEDS_INPUT."))
}

/// For a bare "open X" where no program is called X: what the model should know before it begins. An
/// instruction for every request was not enough: it clicked around for minutes looking for "World Crown".
pub(crate) fn unknown(request: &str, all: &[Program]) -> Option<String> {
    let line = request.lines().next()?.trim().trim_end_matches(['.', '!', '?', ' ']);
    let lower = line.to_ascii_lowercase();
    let cut = |text: &str, starts: &[&str]| starts.iter().find_map(|s| text.starts_with(s).then_some(s.len()));
    let mut at = cut(&lower, &["please ", "can you ", "could you "]).unwrap_or(0);
    at += cut(&lower[at..], &["open up ", "open ", "launch "])?;
    at += cut(&lower[at..], &["the "]).unwrap_or(0);
    let end = lower.len() - if lower.ends_with(" please") { " please".len() } else { 0 };
    let name = line.get(at..end)?.trim();
    let words: Vec<&str> = name.split_whitespace().collect();
    // Longer requests, files, addresses and things in sight explain themselves.
    let explains = ["the", "a", "an", "my", "this", "that", "it", "new", "next", "last", "first", "and", "then", "in", "on", "to", "from"];
    if all.is_empty()
        || words.is_empty()
        || words.len() > 4
        || name.contains(|c: char| !(c.is_alphanumeric() || " '-+&".contains(c)))
        || words.iter().any(|word| explains.contains(&word.to_ascii_lowercase().as_str()))
        || find(name, all).is_ok()
    {
        return None;
    }
    Some(format!(
        "(DeskPilot looked: no program on this computer is called {name:?}. If you know {name:?} as a website, or it is a file, a folder, a setting or something on the screen, open that. If it is none of these, the name was probably misheard or mistyped: then do not click, type or search at all. Your whole answer is one short question asking what was meant, ending with NEEDS_INPUT.)"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_bare_request_for_an_unknown_name_gets_a_note() {
        let all = [program("firefox", "[Desktop Entry]\nType=Application\nName=Firefox\nExec=firefox\n")];
        for asked in ["Open up the World Crown", "please open World Crown.", "Launch World Crown please\nFor this task keep"] {
            assert!(unknown(asked, &all).is_some_and(|note| note.contains("\"World Crown\"")), "{asked}");
        }
        for fine in [
            "Open Firefox",
            "open firefox please",
            "Open a new tab",
            "open my report",
            "open notes.txt",
            "open wikipedia.org",
            "Open Firefox and go to Wikipedia",
            "open",
            "Open the",
            "What is on the screen?",
            "Öffne Firefox",
        ] {
            assert_eq!(unknown(fine, &all), None, "{fine}");
        }
        assert_eq!(unknown("Open up the World Crown", &[]), None);
    }

    fn program(id: &str, text: &str) -> Program {
        describe(id, &format!("[Desktop Entry]\nType=Application\n{text}")).unwrap()
    }

    fn some() -> Vec<Program> {
        vec![
            program("firefox-dev", "Name=Firefox Developer Edition\nGenericName=Web Browser\nExec=/opt/ff/firefox-dev %u"),
            program("firefox", "Name=Firefox Web Browser\nExec=firefox %u"),
            program("google-chrome", "Name=Google Chrome\nGenericName=Web Browser\nExec=/usr/bin/google-chrome-stable %U"),
            program("org.gnome.Calculator", "Name=Calculator\nExec=gnome-calculator"),
            program("xed", "Name=Text Editor\nExec=xed %U"),
            program("nemo", "Name=Files\nExec=nemo %U"),
            program("secret", "Name=Hidden Helper\nExec=helper\nNoDisplay=true"),
        ]
    }

    #[test]
    fn only_chrome_and_its_relatives_are_started_with_names() {
        let line = |exec: &str| program("x", &format!("Name=X\nExec={exec}")).naming().map(|line| line.join(" "));
        let chrome = Some("/usr/bin/google-chrome-stable --force-renderer-accessibility".to_owned());
        assert_eq!(line("/usr/bin/google-chrome-stable %U"), chrome);
        assert_eq!(line("chromium --a=b %U").as_deref(), Some("chromium --force-renderer-accessibility --a=b"));
        assert_eq!(line("chromium --force-renderer-accessibility").as_deref(), Some("chromium --force-renderer-accessibility"));
        for other in ["firefox %u", "/usr/bin/flatpak run com.google.Chrome", "\"/opt/my apps/google-chrome\" %U", "xed"] {
            assert!(line(other).is_none(), "{other}");
        }
    }

    #[test]
    fn programs_are_found_by_the_names_people_use() {
        let all = some();
        for (wanted, id) in [
            ("firefox", "firefox"),
            ("Firefox", "firefox"),
            ("firefox.desktop", "firefox"),
            ("Chrome", "google-chrome"),
            ("google chrome", "google-chrome"),
            ("Calculator", "org.gnome.Calculator"),
            ("gnome-calculator", "org.gnome.Calculator"),
            ("text editor", "xed"),
            ("Files", "nemo"),
            ("Developer Edition", "firefox-dev"),
            ("secret", "secret"),
        ] {
            assert_eq!(find(wanted, &all).unwrap().id, id, "{wanted}");
        }
        let error = find("Web Notepad", &all).unwrap_err();
        assert!(error.contains("Web Notepad") && error.contains("Google Chrome"), "{error}");
        assert!(find("Hidden Helper", &all).is_err());
        assert!(find("", &all).is_err());
    }

    #[test]
    fn descriptions_are_read_with_care() {
        assert!(describe("x", "[Desktop Entry]\nType=Link\nName=Page\nURL=http://a").is_none());
        assert!(describe("x", "[Desktop Entry]\nType=Application\nName=Gone\nHidden=true").is_none());
        assert!(describe("x", "no entry at all").is_none());
        // Names of its extra actions are not its own name.
        let text = "Name=Real\nName[de]=Echt\nExec=\"/usr/bin/real\" %f\n[Desktop Action new]\nName=New Window\nExec=other";
        let real = program("real", text);
        assert_eq!((real.name.as_str(), real.command.as_str()), ("Real", "real"));
    }

    #[test]
    fn folders_are_searched_in_order() {
        let list = folders(Some("/home/me".into()), None, None);
        assert_eq!(list[0], PathBuf::from("/home/me/.local/share/applications"));
        assert!(list.contains(&PathBuf::from("/usr/share/applications")));
        let list = folders(None, Some("/own".into()), Some("/a::/b".into()));
        assert_eq!(list[..3], ["/own/applications", "/a/applications", "/b/applications"].map(PathBuf::from));

        let dir = tempfile::tempdir().unwrap();
        let (own, shared) = (dir.path().join("own"), dir.path().join("shared"));
        std::fs::create_dir_all(own.join("kde")).unwrap();
        std::fs::create_dir_all(&shared).unwrap();
        let write = |path: PathBuf, name: &str| {
            std::fs::write(path, format!("[Desktop Entry]\nType=Application\nName={name}\n")).unwrap();
        };
        write(own.join("app.desktop"), "Mine");
        write(own.join("kde/tool.desktop"), "Tool");
        write(shared.join("app.desktop"), "Shared");
        std::fs::write(shared.join("notes.txt"), "x").unwrap();
        let all = read(&[own, shared, dir.path().join("missing")]);
        assert_eq!(all.len(), 2);
        assert_eq!(find("app", &all).unwrap().name, "Mine");
        assert_eq!(find("tool", &all).unwrap().id, "kde-tool");
    }
}
