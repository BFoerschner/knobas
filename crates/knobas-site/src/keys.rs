//! The keys knobas takes while a site holds the keyboard, and Esc twice
//! (decisions §8 and §9). Pure: the platform hooks turn their native event
//! into a [`Press`], hand it to [`Keyboard::press`] with the time, and act on
//! the [`Claim`].
//!
//! The table is short on purpose. A key knobas takes is a key the site cannot
//! have.

use serde::Serialize;

/// How long the second Esc still counts, in milliseconds. Sent to the page
/// with the site's status, so the bar's cap is down exactly this long
/// (decisions §9, §26 item 4: one constant).
pub const ESC_AGAIN_MS: u32 = 500;

/// A key, as the platform hook names it. Characters are the unshifted
/// character the key types with no modifier, lower case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Escape,
    F5,
    Char(char),
    /// Any key the table does not name.
    Other,
}

/// One key going down.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Press {
    pub key: Option<Key>,
    /// ⌘ on the Mac, Ctrl on Windows.
    pub primary: bool,
    pub shift: bool,
    /// ⌥ on the Mac, Alt on Windows. Ctrl and Alt together are AltGr on
    /// Windows, which types a character and claims nothing.
    pub alt: bool,
    /// Ctrl on the Mac, the Windows key on Windows.
    pub other: bool,
    /// The system says the key is held and this is its repeat.
    pub repeat: bool,
    /// The event's own time stamp, when the platform has one. On the Mac a
    /// key the page did not use comes back with the same stamp (decisions §21
    /// item 4): the same press, which counts once.
    pub stamp: Option<f64>,
}

/// What a claimed key does, sent to the shell as `site:key`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyName {
    Search,
    Settings,
    Timer,
    Reload,
    Back,
    Forward,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Close,
    Bar,
    /// The first Esc: passed to the site, and the second now counts.
    EscArmed,
    /// The second Esc within [`ESC_AGAIN_MS`]: back to where the site was
    /// opened from.
    EscLeave,
    /// ⌘Q on the Mac while a site is alive: quitting asks the sites first.
    Quit,
}

impl KeyName {
    /// The name on the wire.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Settings => "settings",
            Self::Timer => "timer",
            Self::Reload => "reload",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::ZoomIn => "zoom-in",
            Self::ZoomOut => "zoom-out",
            Self::ZoomReset => "zoom-reset",
            Self::Close => "close",
            Self::Bar => "bar",
            Self::EscArmed => "esc-armed",
            Self::EscLeave => "esc-leave",
            Self::Quit => "quit",
        }
    }
}

/// What to do with a press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Claim {
    /// The site's page gets the key.
    pub pass: bool,
    /// What knobas does with it, if anything.
    pub name: Option<KeyName>,
}

impl Claim {
    const PASS: Self = Self {
        pass: true,
        name: None,
    };

    fn take(name: KeyName) -> Self {
        Self {
            pass: false,
            name: Some(name),
        }
    }
}

/// Which platform's conventions a press follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Mac,
    Windows,
}

/// The table of decisions §8, for one press with ⌘ (Ctrl) and nothing else
/// held but what the row allows. `None`: not knobas's.
fn chord(press: &Press, platform: Platform) -> Option<KeyName> {
    if press.other || press.alt {
        return None;
    }
    let key = press.key?;
    if !press.primary {
        // F5 alone reloads on Windows, as in every browser there.
        return (platform == Platform::Windows && key == Key::F5 && !press.shift)
            .then_some(KeyName::Reload);
    }
    let Key::Char(ch) = key else {
        return None;
    };
    // Shift is part of only one row: ⌘+ is ⌘⇧= on most boards.
    if press.shift {
        return (ch == '+' || ch == '=').then_some(KeyName::ZoomIn);
    }
    Some(match ch {
        'k' => KeyName::Search,
        ',' => KeyName::Settings,
        't' => KeyName::Timer,
        'r' => KeyName::Reload,
        '[' => KeyName::Back,
        ']' => KeyName::Forward,
        '+' | '=' => KeyName::ZoomIn,
        '-' => KeyName::ZoomOut,
        '0' => KeyName::ZoomReset,
        'w' => KeyName::Close,
        'l' => KeyName::Bar,
        'q' if platform == Platform::Mac => KeyName::Quit,
        _ => return None,
    })
}

/// One site's keyboard: the table and Esc's timing.
#[derive(Clone, Debug)]
pub struct Keyboard {
    platform: Platform,
    /// When the first Esc went down, while the second still counts.
    armed_at: Option<f64>,
    /// The stamp of the last press seen, to know a press handed back.
    last_stamp: Option<f64>,
}

impl Keyboard {
    #[must_use]
    pub fn new(platform: Platform) -> Self {
        Self {
            platform,
            armed_at: None,
            last_stamp: None,
        }
    }

    /// Whether a first Esc is down and the second still counts at `now`.
    #[must_use]
    pub fn armed(&self, now: f64) -> bool {
        self.armed_at
            .is_some_and(|at| now - at <= f64::from(ESC_AGAIN_MS))
    }

    /// What to do with `press`, which went down at `now` (milliseconds on any
    /// clock that only goes forward). `leave`: Esc has somewhere to go, the
    /// page the site was opened from. With nowhere to go Esc is the site's
    /// alone and arms nothing.
    pub fn press(&mut self, press: &Press, now: f64, leave: bool) -> Claim {
        if let Some(stamp) = press.stamp {
            if self.last_stamp == Some(stamp) {
                // The same press, handed back by the page: it was counted.
                return Claim::PASS;
            }
            self.last_stamp = Some(stamp);
        }
        if press.repeat {
            // A held key counts once. A held chord of knobas's stays knobas's,
            // so the page never sees its repeats either.
            return if chord(press, self.platform).is_some() {
                Claim {
                    pass: false,
                    name: None,
                }
            } else {
                Claim::PASS
            };
        }
        let bare_esc = press.key == Some(Key::Escape)
            && !press.primary
            && !press.shift
            && !press.alt
            && !press.other;
        if !bare_esc {
            self.armed_at = None;
            return chord(press, self.platform).map_or(Claim::PASS, Claim::take);
        }
        if !leave {
            self.armed_at = None;
            return Claim::PASS;
        }
        if self.armed(now) {
            self.armed_at = None;
            return Claim::take(KeyName::EscLeave);
        }
        self.armed_at = Some(now);
        Claim {
            pass: true,
            name: Some(KeyName::EscArmed),
        }
    }

    /// Forget a first Esc: the keyboard went elsewhere.
    pub fn disarm(&mut self) {
        self.armed_at = None;
    }
}
