use std::fmt::Display;
use std::io::IsTerminal;
use std::sync::atomic::{AtomicU8, Ordering};

/// Colors and styles for texts in the terminal.
///
/// Start with a color or a style, chain the others and end with `paint()`:
/// `Color::yellow().bold().paint("Done")`.
///
/// The colors are on when the program writes to a terminal. `NO_COLOR` turns them off,
/// `FORCE_COLOR` turns them on, and [`Color::set_enabled`] decides in the code. When
/// they are off, `paint()` returns the text as it is.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let done = Color::yellow().bold().paint("Done");
///
/// println!("{done}");
/// assert_eq!(Color::remove_colors(&done), "Done");
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color;

/// A set of colors and styles to paint a text, made by [`Color`].
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let title = Color::white().bold().bg_hex("#7628c8");
///
/// println!("{}", title.paint(" ATHENNA "));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Style {
    foreground: Option<Paint>,
    background: Option<Paint>,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
    inverse: bool,
    strikethrough: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Paint {
    /// One of the 16 colors of the terminal, by its code for the text.
    Named(u8),
    Rgb(u8, u8, u8),
}

/// The purple of Athenna.
const PURPLE: Paint = Paint::Rgb(0x76, 0x28, 0xc8);
/// The orange of Athenna.
const ORANGE: Paint = Paint::Rgb(0xf1, 0x8b, 0x0e);

/// 0 when it was not decided yet, 1 when the colors are on and 2 when they are off.
static ENABLED: AtomicU8 = AtomicU8::new(0);

macro_rules! starts {
    ($($name:ident: $what:literal;)*) => {
        impl Color {
            $(
                #[doc = concat!("Start a style with ", $what, ".")]
                ///
                /// # Examples
                ///
                /// ```
                /// # use athenna_common::prelude::*;
                #[doc = concat!("println!(\"{}\", Color::", stringify!($name), "().paint(\"Athenna\"));")]
                /// ```
                pub fn $name() -> Style {
                    Style::default().$name()
                }
            )*
        }
    };
}

starts! {
    bold: "bold text";
    dim: "faint text";
    italic: "italic text";
    underline: "underlined text";
    inverse: "the colors of the text and the background swapped";
    strikethrough: "a line through the text";
    black: "black text";
    gray: "gray text";
    purple: "the purple of Athenna, `#7628c8`";
    yellow: "yellow text";
    cyan: "cyan text";
    white: "white text";
    orange: "the orange of Athenna, `#f18b0e`";
    green: "green text";
    red: "red text";
}

macro_rules! chain {
    ($($name:ident, $field:ident, $value:expr, $what:literal;)*) => {
        impl Style {
            $(
                #[doc = concat!("Add ", $what, ".")]
                ///
                /// # Examples
                ///
                /// ```
                /// # use athenna_common::prelude::*;
                #[doc = concat!("println!(\"{}\", Color::style().", stringify!($name), "().paint(\"Athenna\"));")]
                /// ```
                #[must_use]
                pub fn $name(mut self) -> Self {
                    self.$field = $value;
                    self
                }
            )*
        }
    };
}

chain! {
    bold, bold, true, "bold text";
    dim, dim, true, "faint text";
    italic, italic, true, "italic text";
    underline, underline, true, "a line under the text";
    inverse, inverse, true, "the colors of the text and the background swapped";
    strikethrough, strikethrough, true, "a line through the text";
    black, foreground, Some(Paint::Named(30)), "black text";
    red, foreground, Some(Paint::Named(31)), "red text";
    green, foreground, Some(Paint::Named(32)), "green text";
    yellow, foreground, Some(Paint::Named(33)), "yellow text";
    blue, foreground, Some(Paint::Named(34)), "blue text";
    magenta, foreground, Some(Paint::Named(35)), "magenta text";
    cyan, foreground, Some(Paint::Named(36)), "cyan text";
    white, foreground, Some(Paint::Named(37)), "white text";
    gray, foreground, Some(Paint::Named(90)), "gray text";
    purple, foreground, Some(PURPLE), "text in the purple of Athenna";
    orange, foreground, Some(ORANGE), "text in the orange of Athenna";
    bg_black, background, Some(Paint::Named(30)), "a black background";
    bg_red, background, Some(Paint::Named(31)), "a red background";
    bg_green, background, Some(Paint::Named(32)), "a green background";
    bg_yellow, background, Some(Paint::Named(33)), "a yellow background";
    bg_blue, background, Some(Paint::Named(34)), "a blue background";
    bg_magenta, background, Some(Paint::Named(35)), "a magenta background";
    bg_cyan, background, Some(Paint::Named(36)), "a cyan background";
    bg_white, background, Some(Paint::Named(37)), "a white background";
    bg_gray, background, Some(Paint::Named(90)), "a gray background";
    bg_purple, background, Some(PURPLE), "a background in the purple of Athenna";
    bg_orange, background, Some(ORANGE), "a background in the orange of Athenna";
}

impl Style {
    /// Color the text with a hex color, such as `#7628c8`. A wrong color is ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// println!("{}", Color::style().hex("#7628c8").paint("Athenna"));
    /// ```
    #[must_use]
    pub fn hex(mut self, color: &str) -> Self {
        self.foreground = hex(color).or(self.foreground);
        self
    }

    /// Color the background with a hex color, such as `#f18b0e`. A wrong color is ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// println!("{}", Color::bold().bg_hex("#f18b0e").paint(" DETAILS "));
    /// ```
    #[must_use]
    pub fn bg_hex(mut self, color: &str) -> Self {
        self.background = hex(color).or(self.background);
        self
    }

    /// Paint a text with this style. When the colors are off, the text stays as it is.
    ///
    /// A text that is already painted keeps its colors inside this one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let painted = Color::red().bold().paint(404);
    ///
    /// assert_eq!(Color::remove_colors(&painted), "404");
    /// ```
    pub fn paint(&self, text: impl Display) -> String {
        let mut text = text.to_string();

        if !Color::enabled() {
            return text;
        }

        let foreground = self.foreground.map(|paint| paint.code(false));
        let background = self.background.map(|paint| paint.code(true));
        let layers = [
            (foreground, "39"),
            (background, "49"),
            (self.strikethrough.then(|| "9".to_string()), "29"),
            (self.inverse.then(|| "7".to_string()), "27"),
            (self.underline.then(|| "4".to_string()), "24"),
            (self.italic.then(|| "3".to_string()), "23"),
            (self.dim.then(|| "2".to_string()), "22"),
            (self.bold.then(|| "1".to_string()), "22"),
        ];

        for (open, close) in layers {
            if let Some(open) = open {
                let open = format!("\u{1b}[{open}m");
                let close = format!("\u{1b}[{close}m");

                // An inner text that closes the same layer opens it again.
                text = format!(
                    "{open}{}{close}",
                    text.replace(&close, &format!("{close}{open}"))
                );
            }
        }

        text
    }
}

impl Paint {
    fn code(self, background: bool) -> String {
        match (self, background) {
            (Paint::Named(code), false) => code.to_string(),
            (Paint::Named(code), true) => (code + 10).to_string(),
            (Paint::Rgb(red, green, blue), false) => format!("38;2;{red};{green};{blue}"),
            (Paint::Rgb(red, green, blue), true) => format!("48;2;{red};{green};{blue}"),
        }
    }
}

impl Color {
    /// An empty style, to chain colors and styles from it.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// println!("{}", Color::style().hex("#7628c8").bold().paint("Athenna"));
    /// ```
    pub fn style() -> Style {
        Style::default()
    }

    /// The style of the `trace` logs: gray.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::trace(), Color::gray());
    /// ```
    pub fn trace() -> Style {
        Self::gray()
    }

    /// The style of the `debug` logs: purple.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::debug(), Color::purple());
    /// ```
    pub fn debug() -> Style {
        Self::purple()
    }

    /// The style of the `info` logs: cyan.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::info(), Color::cyan());
    /// ```
    pub fn info() -> Style {
        Self::cyan()
    }

    /// The style of the `success` logs: green.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::success(), Color::green());
    /// ```
    pub fn success() -> Style {
        Self::green()
    }

    /// The style of the `warn` logs: orange.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::warn(), Color::orange());
    /// ```
    pub fn warn() -> Style {
        Self::orange()
    }

    /// The style of the `error` logs: red.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::error(), Color::red());
    /// ```
    pub fn error() -> Style {
        Self::red()
    }

    /// The style of the `fatal` logs: a red background.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::fatal(), Color::style().bg_red());
    /// ```
    pub fn fatal() -> Style {
        Self::style().bg_red()
    }

    /// The style of an HTTP method, such as a purple background for `GET`. An unknown
    /// method is gray.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::method_style("POST"), Color::style().bg_green().bold());
    /// ```
    pub fn method_style(method: &str) -> Style {
        let style = match method.to_ascii_uppercase().as_str() {
            "GET" => Self::style().bg_purple(),
            "HEAD" | "OPTIONS" => Self::style().bg_cyan(),
            "PUT" => Self::style().bg_orange(),
            "PATCH" => Self::style().bg_yellow(),
            "POST" => Self::style().bg_green(),
            "DELETE" => Self::style().bg_red(),
            _ => Self::style().bg_gray(),
        };

        style.bold()
    }

    /// An HTTP method painted with its color, with a space on each side: ` GET `.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::remove_colors(&Color::http_method("GET")), " GET ");
    /// ```
    pub fn http_method(method: &str) -> String {
        Self::method_style(method).paint(format!(" {method} "))
    }

    /// An HTTP status painted by its group: green for 2xx, cyan for 3xx, orange for 4xx
    /// and red for 5xx.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::remove_colors(&Color::status_code(404)), " 404 ");
    /// ```
    pub fn status_code(status: u16) -> String {
        let style = match status {
            200..=299 => Self::style().bg_green(),
            300..=399 => Self::style().bg_cyan(),
            400..=499 => Self::style().bg_orange(),
            500.. => Self::style().bg_red(),
            _ => Self::style().bg_gray(),
        };

        style.bold().paint(format!(" {status} "))
    }

    /// Remove the colors and styles of a text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::remove_colors("\u{1b}[33mDone\u{1b}[39m"), "Done");
    /// ```
    pub fn remove_colors(text: &str) -> String {
        let mut clean = String::with_capacity(text.len());
        let mut characters = text.chars().peekable();

        while let Some(character) = characters.next() {
            let starts = match character {
                '\u{1b}' => characters.next_if_eq(&'[').is_some(),
                '\u{9b}' => true,
                _ => false,
            };

            if !starts {
                clean.push(character);
                continue;
            }

            // The parameters and the end of the code, such as `1;33m`.
            for code in characters.by_ref() {
                if code.is_ascii_alphabetic() || matches!(code, '=' | '<' | '>' | '@' | '~') {
                    break;
                }
            }
        }

        clean
    }

    /// The same as [`Color::remove_colors`].
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Color::remove("\u{1b}[1mDone\u{1b}[22m"), "Done");
    /// ```
    pub fn remove(text: &str) -> String {
        Self::remove_colors(text)
    }

    /// Paint the parts of a text written as `({yellow,bold} some text)`.
    ///
    /// The names are the ones of the chain, in camel case or snake case: `bgRed` or
    /// `bg_red`. Unknown names are ignored.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let text = Color::apply("Run ({yellow,bold} cargo test) again");
    ///
    /// assert_eq!(Color::remove_colors(&text), "Run cargo test again");
    /// ```
    pub fn apply(text: &str) -> String {
        let mut painted = String::with_capacity(text.len());
        let mut rest = text;

        while let Some(start) = rest.find("({") {
            let template = &rest[start + 2..];
            let Some((names, after)) = template.split_once('}') else {
                break;
            };
            let Some((content, after)) = after
                .strip_prefix(' ')
                .and_then(|body| body.split_once(')'))
            else {
                painted.push_str(&rest[..start + 2]);
                rest = template;
                continue;
            };
            let style = names
                .split(',')
                .fold(Self::style(), |style, name| style.named(name.trim()));

            painted.push_str(&rest[..start]);
            painted.push_str(&style.paint(content.trim()));
            rest = after;
        }

        painted.push_str(rest);
        painted
    }

    /// Whether the colors are on.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// if Color::enabled() {
    ///     println!("{}", Color::green().paint("The terminal has colors"));
    /// }
    /// ```
    pub fn enabled() -> bool {
        match ENABLED.load(Ordering::Relaxed) {
            1 => true,
            2 => false,
            _ => {
                let enabled = detect();

                ENABLED.store(if enabled { 1 } else { 2 }, Ordering::Relaxed);
                enabled
            }
        }
    }

    /// Turn the colors on or off for the whole program.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// Color::set_enabled(false);
    ///
    /// assert_eq!(Color::green().paint("ok"), "ok");
    /// ```
    pub fn set_enabled(enabled: bool) {
        ENABLED.store(if enabled { 1 } else { 2 }, Ordering::Relaxed);
    }
}

impl Style {
    /// The style with one more color or style, by its name in a template.
    fn named(self, name: &str) -> Self {
        match name.replace('_', "").to_ascii_lowercase().as_str() {
            "bold" => self.bold(),
            "dim" => self.dim(),
            "italic" => self.italic(),
            "underline" => self.underline(),
            "inverse" => self.inverse(),
            "strikethrough" => self.strikethrough(),
            "black" => self.black(),
            "red" => self.red(),
            "green" => self.green(),
            "yellow" => self.yellow(),
            "blue" => self.blue(),
            "magenta" => self.magenta(),
            "cyan" => self.cyan(),
            "white" => self.white(),
            "gray" | "grey" => self.gray(),
            "purple" => self.purple(),
            "orange" => self.orange(),
            "bgblack" => self.bg_black(),
            "bgred" => self.bg_red(),
            "bggreen" => self.bg_green(),
            "bgyellow" => self.bg_yellow(),
            "bgblue" => self.bg_blue(),
            "bgmagenta" => self.bg_magenta(),
            "bgcyan" => self.bg_cyan(),
            "bgwhite" => self.bg_white(),
            "bggray" | "bggrey" => self.bg_gray(),
            "bgpurple" => self.bg_purple(),
            "bgorange" => self.bg_orange(),
            _ => self,
        }
    }
}

fn hex(color: &str) -> Option<Paint> {
    let color = color.strip_prefix('#').unwrap_or(color);
    let color = match color.len() {
        3 => color.chars().flat_map(|digit| [digit, digit]).collect(),
        6 => color.to_string(),
        _ => return None,
    };
    let value = u32::from_str_radix(&color, 16).ok()?;
    let [_, red, green, blue] = value.to_be_bytes();

    Some(Paint::Rgb(red, green, blue))
}

/// The colors are on in a terminal, unless `NO_COLOR` is set. `FORCE_COLOR` turns them on
/// anywhere, except with the value `0`.
fn detect() -> bool {
    if let Some(force) = std::env::var_os("FORCE_COLOR") {
        return force != "0" && force != "false";
    }

    if std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty()) {
        return false;
    }

    std::io::stdout().is_terminal()
}
