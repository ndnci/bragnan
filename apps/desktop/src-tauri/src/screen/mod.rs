//! What is on this screen (ADR-0147): a picture made smaller, and the words of the front window. The windows of
//! password managers are covered before anything leaves the computer, and a locked screen shows nothing.

use bragnan_computer::answer::{Failed, Item, Screen, Window};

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

pub async fn look() -> Result<Screen, Failed> {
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

#[cfg_attr(
    not(any(target_os = "linux", windows)),
    expect(dead_code, reason = "nothing is seen there")
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
#[derive(Debug, Clone)]
struct Shown {
    app: String,
    /// The file of its program, where the name of the program says something else.
    file: String,
    title: String,
    area: Area,
}

#[cfg(any(target_os = "linux", windows))]
impl Shown {
    fn secret(&self) -> bool {
        [&self.app, &self.file, &self.title]
            .into_iter()
            .any(|n| keeps_passwords(n))
    }
}

/// Something in the front window, where it is on the screen.
#[cfg(any(target_os = "linux", windows))]
#[derive(Debug, Clone, Default)]
struct Thing {
    kind: String,
    name: String,
    holds: Option<String>,
    middle: Option<(i32, i32)>,
}

/// What was seen, before it is made ready to leave.
#[cfg(any(target_os = "linux", windows))]
struct Seen {
    picture: RgbImage,
    /// Where the picture is on the whole screen.
    area: Area,
    /// Those that show, the front one first.
    windows: Vec<Shown>,
    /// Areas to cover besides: a window may have moved while the picture was taken, and some that are not told among
    /// the windows, as a menu or a panel, may belong to a program that keeps passwords.
    also: Vec<Shown>,
    things: Vec<Thing>,
    more: bool,
}

#[cfg(any(target_os = "linux", windows))]
impl Seen {
    fn given(mut self) -> Result<Screen, Failed> {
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
        let secret = self.windows.first().is_some_and(Shown::secret);
        let (picture, scale) = smaller(self.picture);
        let (width, height) = picture.dimensions();
        let mut jpeg = Vec::new();
        DynamicImage::ImageRgb8(picture)
            .write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, QUALITY))
            .map_err(|e| Failed::System { said: e.to_string() })?;
        let origin = self.area;
        let things = if secret { Vec::new() } else { self.things };
        let more = self.more || things.len() > THINGS;
        #[allow(clippy::cast_possible_truncation)]
        let there = |(x, y): (i32, i32)| {
            origin.holds((x, y)).then(|| {
                let scaled = |v: i32| (f64::from(v) * scale).round() as i32;
                (scaled(x - origin.x), scaled(y - origin.y))
            })
        };
        Ok(Screen {
            picture: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, jpeg),
            width,
            height,
            windows: self
                .windows
                .iter()
                .filter(|w| !w.secret())
                .take(WINDOWS)
                .map(|w| Window {
                    app: cut(&w.app),
                    title: cut(&w.title),
                })
                .collect(),
            items: (1..)
                .zip(things.into_iter().take(THINGS))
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
        })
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

#[cfg(all(test, any(target_os = "linux", windows)))]
#[allow(clippy::unwrap_used)]
mod tests {
    use base64::Engine as _;

    use super::*;

    fn window(app: &str, title: &str, x: i32, y: i32) -> Shown {
        Shown {
            app: app.into(),
            file: String::new(),
            title: title.into(),
            area: Area {
                x,
                y,
                width: 100,
                height: 100,
            },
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
                    holds: None,
                    middle: Some((1200, 100)),
                },
                Thing {
                    name: "elsewhere".into(),
                    middle: Some((10, 10)),
                    ..Thing::default()
                },
            ],
            more: false,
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
        let given = seen(vec![window("editor", "notes.txt", 1100, 50)])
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
        let given = seen(vec![
            window("KeePassXC", "Bank - KeePassXC", 950, -50),
            window("editor", "a", 1500, 500),
        ])
        .given()
        .unwrap();
        assert!(pixel(&given, 5, 5) < 60, "it still shows");
        assert!(pixel(&given, 60, 60) > 200, "too much is covered");
        assert_eq!(given.covered, ["KeePassXC"]);
        assert!(given.items.is_empty(), "its words are given");
        assert_eq!(given.windows.len(), 1);
        assert_eq!(given.windows[0].title, "a");

        // Moved while the picture was taken.
        let mut moved = seen(vec![window("editor", "a", 1500, 500)]);
        moved.also.push(window("firefox", "Bitwarden Web vault", 1000, 0));
        let given = moved.given().unwrap();
        assert!(pixel(&given, 25, 25) < 60);
        assert_eq!(given.items.len(), 2);
    }

    #[test]
    fn a_program_is_known_by_its_file_when_its_name_says_something_else() {
        let mut w = window("Vault", "Bank", 1000, 0);
        w.file = "KeePass".into();
        let given = seen(vec![w]).given().unwrap();
        assert!(pixel(&given, 25, 25) < 60 && given.windows.is_empty());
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
