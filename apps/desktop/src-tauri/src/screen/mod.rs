//! What is on this screen (ADR-0147): a picture made smaller, and the words of the front window. The windows of
//! password managers are covered before anything leaves the computer, and a locked screen shows nothing.
//! And what is done there with the mouse and the keyboard, on what was seen last (`hands.rs`).

use std::time::Instant;

use bragnan_computer::answer::{Failed, Item, Screen, Window};

#[cfg(any(target_os = "linux", windows))]
mod hands;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(any(target_os = "linux", windows))]
use image::{DynamicImage, RgbImage, codecs::jpeg::JpegEncoder, imageops::FilterType};

/// The longest side of the picture that is given: enough to read a window, and what models take whole.
const LONGEST: u32 = 1400;
const QUALITY: u8 = 80;
/// The windows, the things of the front one and the characters of each that are given.
const WINDOWS: usize = 30;
const THINGS: usize = 250;
const WORDS: usize = 300;

/// Whether this system lets Bragnan see the screen. macOS forgets the permission of an app that is not signed at
/// each of its updates.
pub const POSSIBLE: bool = cfg!(any(target_os = "linux", windows));

/// What is on the screen, and what is kept of it here for what is done next.
pub async fn look() -> Result<(Screen, Last), Failed> {
    #[cfg(target_os = "linux")]
    return linux::look().await?.given();
    #[cfg(windows)]
    return tokio::task::spawn_blocking(windows::look)
        .await
        .map_err(|e| Failed::System { said: e.to_string() })??
        .given();
    #[cfg(not(any(target_os = "linux", windows)))]
    Err(Failed::NoScreen)
}

/// Uses the mouse or the keyboard on what was seen last.
pub async fn act(last: Last, act: &bragnan_computer::order::Act) -> Result<(), Failed> {
    #[cfg(any(target_os = "linux", windows))]
    return hands::act(last, act).await;
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = (last, act);
        Err(Failed::NoScreen)
    }
}

/// The title of the window that says that Bragnan uses the mouse and the keyboard. It is above the others, and never the
/// one the person works in.
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    expect(dead_code, reason = "nothing is done there")
)]
pub const BAND: &str = "Bragnan ✋";

/// What a look leaves here. None of it goes to the instance.
#[derive(Debug, Clone)]
#[cfg_attr(
    not(any(target_os = "linux", windows)),
    expect(dead_code, reason = "nothing is done there")
)]
pub struct Last {
    at: Instant,
    #[cfg(any(target_os = "linux", windows))]
    front: Option<Shown>,
    area: Area,
    /// Pixels of the picture for one of the screen.
    scale: f64,
    size: (u32, u32),
    #[cfg(any(target_os = "linux", windows))]
    things: Vec<Thing>,
    /// Where the pointer was. The person who moves it has their hand on the computer.
    pointer: Option<(i32, i32)>,
}

impl Last {
    /// A point of the screen that was seen.
    pub fn place(&self) -> (i32, i32) {
        self.area.middle()
    }

    /// The person has just answered a question here: the pointer is not where it was.
    pub fn answered(&mut self) {
        self.pointer = None;
    }
}

#[cfg_attr(
    not(any(target_os = "linux", windows)),
    expect(dead_code, reason = "nothing is seen there")
)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Area {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[cfg(any(target_os = "linux", windows))]
impl Area {
    fn middle(self) -> (i32, i32) {
        (
            self.x.saturating_add((self.width / 2).cast_signed()),
            self.y.saturating_add((self.height / 2).cast_signed()),
        )
    }

    fn holds(self, (x, y): (i32, i32)) -> bool {
        x >= self.x
            && y >= self.y
            && i64::from(x) < i64::from(self.x) + i64::from(self.width)
            && i64::from(y) < i64::from(self.y) + i64::from(self.height)
    }
}

/// A window as its system tells it.
#[cfg(any(target_os = "linux", windows))]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Shown {
    /// What the system calls it; nothing where it does not say.
    id: u64,
    /// The one the person works in, whatever is above it.
    active: bool,
    /// A menu or a panel, which the system does not count among the windows.
    loose: bool,
    app: String,
    /// The file of its program, where the name of the program says something else.
    file: String,
    title: String,
    area: Area,
}

#[cfg(any(target_os = "linux", windows))]
impl Shown {
    fn band(&self) -> bool {
        self.title == BAND && plain(&self.app).contains("bragnan")
    }

    fn secret(&self) -> bool {
        [&self.app, &self.file, &self.title]
            .into_iter()
            .any(|n| keeps_passwords(n))
    }

    /// Nothing is pressed or written there: what keeps passwords, what runs commands, what the system asks its person,
    /// and Bragnan itself, in its app or in a browser, where approvals are given.
    fn closed(&self) -> bool {
        self.secret()
            || out_of_hand(&self.app)
            || out_of_hand(&self.file)
            || plain(&self.title).contains("bragnan")
    }
}

/// The window the person works in, whatever is above it; the highest one when the system does not say. Never the band.
#[cfg(any(target_os = "linux", windows))]
fn front(windows: &[Shown]) -> Option<&Shown> {
    let mut all = windows.iter().filter(|w| !w.band() && !w.loose);
    all.clone().find(|w| w.active).or_else(|| all.next())
}

/// Something in the front window, where it is on the screen.
#[cfg(any(target_os = "linux", windows))]
#[derive(Debug, Clone, Default)]
struct Thing {
    kind: String,
    name: String,
    holds: Option<String>,
    middle: Option<(i32, i32)>,
    /// A field for a password.
    secret: bool,
    /// How its program is asked for it again.
    #[cfg(target_os = "linux")]
    reach: Option<linux::At>,
}

/// What was seen, before it is made ready to leave.
#[cfg(any(target_os = "linux", windows))]
struct Seen {
    picture: RgbImage,
    /// Where the picture is on the whole screen.
    area: Area,
    /// Those that show, from the highest to the lowest.
    windows: Vec<Shown>,
    /// Areas to cover besides: a window may have moved while the picture was taken, and some that are not told among
    /// the windows, as a menu or a panel, may belong to a program that keeps passwords.
    also: Vec<Shown>,
    things: Vec<Thing>,
    more: bool,
    pointer: Option<(i32, i32)>,
}

#[cfg(any(target_os = "linux", windows))]
impl Seen {
    fn given(mut self) -> Result<(Screen, Last), Failed> {
        let mut covered: Vec<String> = Vec::new();
        for w in self.windows.iter().chain(&self.also).filter(|w| w.secret()) {
            cover(&mut self.picture, self.area, w.area);
            let name = cut(if w.app.is_empty() { &w.title } else { &w.app });
            // Known by its name first, then by its file for a menu or a panel of it.
            let known = |c: &String| plain(c).contains(&plain(&name)) || plain(&name).contains(&plain(c));
            if !covered.iter().any(known) {
                covered.push(name);
            }
        }
        let secret = front(&self.windows).is_some_and(Shown::secret);
        let (picture, scale) = smaller(self.picture);
        let (width, height) = picture.dimensions();
        let mut jpeg = Vec::new();
        DynamicImage::ImageRgb8(picture)
            .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, QUALITY))
            .map_err(|e| Failed::System { said: e.to_string() })?;
        let origin = self.area;
        let mut things = if secret { Vec::new() } else { self.things };
        let more = self.more || things.len() > THINGS;
        things.truncate(THINGS);
        let last = Last {
            at: Instant::now(),
            front: front(&self.windows).cloned(),
            area: self.area,
            scale,
            size: (width, height),
            things: things.clone(),
            pointer: self.pointer,
        };
        #[allow(clippy::cast_possible_truncation)]
        let there = |(x, y): (i32, i32)| {
            origin.holds((x, y)).then(|| {
                let scaled = |v: i32| (f64::from(v) * scale).round() as i32;
                (scaled(x - origin.x), scaled(y - origin.y))
            })
        };
        let first = front(&self.windows);
        let screen = Screen {
            picture: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, jpeg),
            width,
            height,
            windows: first
                .into_iter()
                .chain(self.windows.iter().filter(|w| Some(*w) != first))
                .filter(|w| !w.secret() && !w.band())
                .take(WINDOWS)
                .map(|w| Window {
                    app: cut(&w.app),
                    title: cut(&w.title),
                })
                .collect(),
            items: (1..)
                .zip(things)
                .map(|(number, t)| Item {
                    number,
                    kind: cut(&t.kind),
                    name: cut(&t.name),
                    holds: t.holds.as_deref().map(cut),
                    at: t.middle.and_then(there),
                })
                .collect(),
            more,
            covered,
        };
        Ok((screen, last))
    }
}

#[cfg(any(target_os = "linux", windows))]
fn cut(text: &str) -> String {
    text.trim().chars().take(WORDS).collect()
}

/// Nothing is left of what is there.
#[cfg(any(target_os = "linux", windows))]
fn cover(picture: &mut RgbImage, of: Area, area: Area) {
    let (width, height) = picture.dimensions();
    let within = |at: i32, long: u32, origin: i32, most: u32| {
        let from = i64::from(at) - i64::from(origin);
        let clamp = |v: i64| u32::try_from(v.clamp(0, i64::from(most))).unwrap_or(0);
        clamp(from)..clamp(from + i64::from(long))
    };
    for y in within(area.y, area.height, of.y, height) {
        for x in within(area.x, area.width, of.x, width) {
            picture.put_pixel(x, y, image::Rgb([24, 24, 27]));
        }
    }
}

#[cfg(any(target_os = "linux", windows))]
fn smaller(picture: RgbImage) -> (RgbImage, f64) {
    let (width, height) = picture.dimensions();
    let longest = width.max(height).max(1);
    if longest <= LONGEST {
        return (picture, 1.0);
    }
    let scale = f64::from(LONGEST) / f64::from(longest);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let side = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
    let small = image::imageops::resize(&picture, side(width), side(height), FilterType::Triangle);
    (small, scale)
}

/// Words that name a program that keeps passwords or the codes that go with them, or the page of a browser that
/// does, wherever they are.
// cspell:disable
const KEEPERS: &[&str] = &[
    "1password",
    "bitwarden",
    "vaultwarden",
    "keepass",
    "dashlane",
    "lastpass",
    "enpass",
    "nordpass",
    "protonpass",
    "roboform",
    "keepersecurity",
    "padloc",
    "buttercup",
    "passbolt",
    "psono",
    "authy",
    "gnomeauthenticator",
    "worldsecrets",
    "kwalletmanager",
    "seahorse",
    "stickypassword",
    "truekey",
    "myki",
    "gopass",
    "qtpass",
    "passwordsafe",
    "pwsafe",
    "zohovault",
    "protonauthenticator",
    "enteauth",
    // What Linux keeps of a longer name.
    "gnomeauthentic",
    // The page of Chrome and of its relatives, in the languages of Bragnan.
    "passwordmanager",
    "gestionnairedemotsdepasse",
    "gestordecontrasenas",
    "administradordecontrasenas",
    "gestoredellepassword",
    "passwortmanager",
    "wachtwoordmanager",
    "wachtwoordbeheer",
    "gestordepalavraspasse",
    "gestordesenhas",
    "gerenciadordesenhas",
    "losenordshanterar",
    "adgangskodeadministration",
    "passordbehandling",
    "passordadministrering",
    "salasanojenhallinta",
    "密码管理",
    "パスワードマネージャ",
    "비밀번호관리",
    "مديركلماتالمرور",
    "पासवरडमैनेजर",
    "parolmeneceri",
    "գաղտնաբառերիկառավարիչ",
    "პაროლებისმმართველი",
    "sifreyoneticisi",
    "менеджерпаролей",
    "менеджерпаролів",
    "диспетчерпаролів",
];

/// How a browser names its own list of passwords, which begins the title of its window: Firefox adds its name after.
const LISTS: &[&str] = &[
    "passwords",
    "savedpasswords",
    "aboutlogins",
    "motsdepasse",
    "contrasenas",
    "password",
    "passworter",
    "wachtwoorden",
    "palavraspasse",
    "senhas",
    "losenord",
    "adgangskoder",
    "passord",
    "salasanat",
    "密码",
    "パスワード",
    "비밀번호",
    "كلماتالمرور",
    "पासवरड",
    "parollar",
    "գաղտնաբառեր",
    "პაროლები",
    "parolalar",
    "sifreler",
    "пароли",
    "паролі",
];
// cspell:enable

/// Whether a program, a window or a page keeps passwords, from its name. One that only speaks of them is covered too:
/// that costs a look, the other mistake costs a password.
fn keeps_passwords(name: &str) -> bool {
    let plain = plain(name);
    KEEPERS.iter().any(|k| plain.contains(k))
        || ["secrets", "passwords", "keeper", "authenticator"].contains(&plain.as_str())
        // “Passwords — Mozilla Firefox”: alone before the name of the browser.
        || name
            .split(['-', '—', '–'])
            .next()
            .is_some_and(|first| LISTS.contains(&self::plain(first).as_str()))
}

/// The letters and digits of a name, without case nor accents.
fn plain(name: &str) -> String {
    name.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .map(|c| match c {
            // cspell:disable-next-line
            'á' | 'à' | 'â' | 'ä' | 'å' | 'ã' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'ı' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            'ş' => 's',
            other => other,
        })
        .collect()
}

#[cfg(any(target_os = "linux", windows))]
/// Whether two names are the same thing on the screen: one of them went to the assistant and came back, cut when it was
/// long, with marks in the place of what cannot be seen.
fn same_name(seen: &str, said: &str) -> bool {
    let (seen_, said_) = (plain(seen), plain(said));
    if seen_.is_empty() || said_.is_empty() {
        return cut(seen).trim() == said.trim();
    }
    seen_ == said_ || (said_.chars().count() >= 100 && seen_.starts_with(&said_))
}

/// Programs that run what is typed in them, or that ask in the name of the system: for a command, a program is
/// allowed by its name (ADR-0144).
#[cfg(any(target_os = "linux", windows))]
// cspell:disable
const OUT_OF_HAND: &[&str] = &[
    "terminal",
    "konsole",
    "xterm",
    "rxvt",
    "alacritty",
    "wezterm",
    "ghostty",
    "tilix",
    "terminator",
    "guake",
    "yakuake",
    "ptyxis",
    "powershell",
    "commandprompt",
    "conhost",
    "polkit",
    "pinentry",
    "askpass",
    "gcrprompter",
    "credentialuibroker",
    "xdgdesktopportal",
    "kwalletd",
    "kdesu",
    "mintty",
    "coolretroterm",
    "terminology",
    "gnomeconsole",
    // What starts programs: a panel, a menu, a box where a command is typed.
    "plasmashell",
    "krunner",
    "gnomeshell",
    "cinnamon",
    "xfce4panel",
    "xfce4appfinder",
    "matepanel",
    "lxqtpanel",
    "lxqtrunner",
    "ulauncher",
    "albert",
    "searchhost",
    "searchapp",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "powertoys",
    "bragnan",
];
// cspell:enable
/// Names too short to be looked for inside others.
#[cfg(any(target_os = "linux", windows))]
const OUT_OF_HAND_WHOLE: &[&str] = &[
    "foot", "kitty", "warp", "hyper", "cmd", "pwsh", "kgx", "st", "consent", "tilda", "rofi", "wofi", "dmenu",
];

#[cfg(any(target_os = "linux", windows))]
fn out_of_hand(app: &str) -> bool {
    let whole = plain(app);
    OUT_OF_HAND.iter().any(|n| whole.contains(n))
        || app
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| OUT_OF_HAND_WHOLE.contains(&word))
}

#[cfg(all(test, any(target_os = "linux", windows)))]
#[allow(clippy::unwrap_used)]
mod tests {
    use base64::Engine as _;

    use super::*;

    fn window(app: &str, title: &str, x: i32, y: i32) -> Shown {
        Shown {
            app: app.into(),
            title: title.into(),
            area: Area {
                x,
                y,
                width: 100,
                height: 100,
            },
            ..Shown::default()
        }
    }

    fn seen(windows: Vec<Shown>) -> Seen {
        Seen {
            picture: RgbImage::from_pixel(2800, 1000, image::Rgb([255, 255, 255])),
            area: Area {
                x: 1000,
                y: 0,
                width: 2800,
                height: 1000,
            },
            windows,
            also: vec![],
            things: vec![
                Thing {
                    kind: "button".into(),
                    name: "Save".into(),
                    middle: Some((1200, 100)),
                    ..Thing::default()
                },
                Thing {
                    name: "elsewhere".into(),
                    middle: Some((10, 10)),
                    ..Thing::default()
                },
            ],
            more: false,
            pointer: None,
        }
    }

    fn pixel(screen: &Screen, x: u32, y: u32) -> u8 {
        let jpeg = base64::engine::general_purpose::STANDARD
            .decode(&screen.picture)
            .unwrap();
        image::load_from_memory(&jpeg)
            .unwrap()
            .to_rgb8()
            .get_pixel(x, y)
            .0[0]
    }

    #[test]
    fn a_picture_is_smaller_and_things_are_where_it_shows_them() {
        let (given, _) = seen(vec![window("editor", "notes.txt", 1100, 50)])
            .given()
            .unwrap();
        assert_eq!((given.width, given.height), (1400, 500));
        assert_eq!(given.items[0].at, Some((100, 50)));
        assert_eq!(given.items[1].at, None, "on another screen");
        assert!(given.covered.is_empty() && pixel(&given, 75, 50) > 200);
    }

    #[test]
    fn password_managers_are_covered_and_say_nothing() {
        // In front, with a part of it outside the picture.
        let (given, last) = seen(vec![
            window("KeePassXC", "Bank - KeePassXC", 950, -50),
            window("editor", "a", 1500, 500),
        ])
        .given()
        .unwrap();
        assert!(pixel(&given, 5, 5) < 60, "it still shows");
        assert!(pixel(&given, 60, 60) > 200, "too much is covered");
        assert_eq!(given.covered, ["KeePassXC"]);
        assert!(given.items.is_empty(), "its words are given");
        assert!(last.things.is_empty());
        assert_eq!(given.windows.len(), 1);
        assert_eq!(given.windows[0].title, "a");

        // Moved while the picture was taken.
        let mut moved = seen(vec![window("editor", "a", 1500, 500)]);
        moved.also.push(window("firefox", "Bitwarden Web vault", 1000, 0));
        let (given, _) = moved.given().unwrap();
        assert!(pixel(&given, 25, 25) < 60);
        assert_eq!(given.items.len(), 2);
    }

    #[test]
    fn some_windows_are_out_of_hand() {
        // cspell:ignore gedit keepassxc
        for (app, title) in [
            ("gnome-terminal-server Gnome-terminal", "ada@desk: ~"),
            ("foot", "~"),
            ("WindowsTerminal.exe", "Windows PowerShell"),
            ("cmd.exe", ""),
            ("krunner", ""),
            ("org.gnome.Console", "~"),
            ("polkit-gnome-authentication-agent-1", "Authenticate"),
            ("bragnan-desktop Bragnan-desktop", "This computer"),
            ("firefox", "Bragnan — Mozilla Firefox"),
            ("keepassxc", "Vault"),
        ] {
            assert!(window(app, title, 0, 0).closed(), "{app} {title}");
        }
        for (app, title) in [
            ("firefox", "Best foot forward"),
            ("libreoffice Calc", "Invoices.ods"),
            ("gedit", "statement.txt"),
        ] {
            assert!(!window(app, title, 0, 0).closed(), "{app} {title}");
        }
    }

    #[test]
    fn a_program_is_known_by_its_file_when_its_name_says_something_else() {
        let mut w = window("Vault", "Bank", 1000, 0);
        w.file = "KeePass".into();
        let (given, _) = seen(vec![w]).given().unwrap();
        assert!(pixel(&given, 25, 25) < 60 && given.windows.is_empty());
    }

    #[test]
    fn a_command_line_is_known_by_its_file() {
        // What Windows calls it, in the language of the system.
        let mut w = window("Interpréteur de commandes Windows", "ada", 0, 0);
        assert!(!w.closed());
        w.file = "cmd.exe".into();
        assert!(w.closed());
    }

    #[test]
    fn a_program_that_keeps_passwords_is_known_by_its_name() {
        // cspell:ignore keepassxc belmoussaoui Gestionnaire Contraseñas Parolalar
        for name in [
            "org.keepassxc.KeePassXC",
            "1Password",
            "Bitwarden",
            "Proton Pass",
            "org.gnome.World.Secrets",
            "Passwords",
            "com.belmoussaoui.gnome-authenticator",
            "gnome-authentic",
            "authenticator",
            "Keeper Password Manager",
            "Password Safe",
            "Proton Authenticator",
            "Google Password Manager - Google Chrome",
            "Gestionnaire de mots de passe de Google - Google Chrome",
            "Passwords — Mozilla Firefox",
            "Mots de passe — Mozilla Firefox",
            "Contraseñas — Mozilla Firefox",
            "Parolalar — Mozilla Firefox",
        ] {
            assert!(keeps_passwords(name), "{name}");
        }
        for word in KEEPERS.iter().chain(LISTS) {
            assert_eq!(plain(word), *word, "never found as it is written");
        }
        for name in [
            "firefox",
            "Bookkeeper 3",
            "Compass",
            "secrets of the sea.pdf",
            "How to change a password - Google Chrome",
            "Passwords of the ancients.pdf",
            "",
        ] {
            assert!(!keeps_passwords(name), "{name}");
        }
    }
}
