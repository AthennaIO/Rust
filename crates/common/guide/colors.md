# Colors

> **TL;DR** Start with a color of `Color`, chain styles and end with `paint()`. The colors
> turn off by themselves when the output is not a terminal.

- [Introduction](#introduction)
- [Painting a Text](#painting-a-text)
- [Available Colors and Styles](#available-colors-and-styles)
    - [Hex Colors](#hex-colors)
- [Colors of Logs](#colors-of-logs)
- [HTTP Methods and Statuses](#http-methods-and-statuses)
- [Templates](#templates)
- [Removing Colors](#removing-colors)
- [Turning Colors On and Off](#turning-colors-on-and-off)

## Introduction

When your application writes to the terminal, colors help the reader find what matters.
`Color` paints a text: start with a color or a style, chain the others, and end with
`paint()`:

```rust
use athenna::prelude::*;

let done = Color::green().bold().paint("Done");

println!("{done}");
assert_eq!(Color::remove_colors(&done), "Done");
```

The colors are on when the program writes to a terminal. Otherwise, such as when the output
goes to a file, `paint()` returns the text as it is.

## Painting a Text

Each method of the chain returns a `Style`, which you may keep and use many times.
`paint()` takes anything that can be printed, such as a number:

```rust
# use athenna::prelude::*;
let title = Color::white().bold().bg_hex("#7628c8");
let status = Color::red().bold().paint(404);

println!("{}", title.paint(" ATHENNA "));
assert_eq!(Color::remove_colors(&status), "404");
```

A text that is already painted keeps its colors inside another one. When the inner color
ends, the outer one starts again:

```rust standalone_crate
# use athenna::prelude::*;
Color::set_enabled(true);

let name = Color::cyan().paint("Ana");
let line = Color::gray().paint(format!("Welcome, {name}!"));

assert!(line.contains(&name));
assert_eq!(Color::remove_colors(&line), "Welcome, Ana!");
```

## Available Colors and Styles

A `Style` has these methods, which you may chain in any order:

| Method | What it does |
| --- | --- |
| `bold()` | Bold text |
| `dim()` | Faint text |
| `italic()` | Italic text |
| `underline()` | A line under the text |
| `inverse()` | Swaps the colors of the text and of the background |
| `strikethrough()` | A line through the text |
| `black()`, `red()`, `green()`, `yellow()`, `blue()`, `magenta()`, `cyan()`, `white()`, `gray()` | Text in a color of the terminal |
| `purple()` | Text in the purple of Athenna, `#7628c8` |
| `orange()` | Text in the orange of Athenna, `#f18b0e` |
| `bg_black()`, `bg_red()`, `bg_green()`, `bg_yellow()`, `bg_blue()`, `bg_magenta()`, `bg_cyan()`, `bg_white()`, `bg_gray()` | A background in a color of the terminal |
| `bg_purple()`, `bg_orange()` | A background in the purple or the orange of Athenna |
| `hex("#7628c8")` | Text in any color |
| `bg_hex("#f18b0e")` | A background in any color |
| `paint(text)` | The text with the colors and styles |

`Color` starts a chain with any of the six styles, and with the colors of the text except
`blue()` and `magenta()`. To start with one of those, with a background, or with a hex
color, use `Color::style()`, which is an empty style:

```rust
# use athenna::prelude::*;
let alert = Color::style().bg_red().white().bold();
let link = Color::style().blue().underline();

println!("{} {}", alert.paint(" FAILED "), link.paint("https://example.com"));
assert_eq!(Color::bold(), Color::style().bold());
assert_eq!(Color::purple(), Color::style().hex("#7628c8"));
# assert_eq!(Color::orange(), Color::style().hex("#f18b0e"));
# assert_eq!(Color::style().bg_purple(), Color::style().bg_hex("#7628c8"));
# assert_eq!(Color::style().bg_orange(), Color::style().bg_hex("#f18b0e"));
# assert_eq!(Color::dim(), Color::style().dim());
# assert_eq!(Color::italic(), Color::style().italic());
# assert_eq!(Color::underline(), Color::style().underline());
# assert_eq!(Color::inverse(), Color::style().inverse());
# assert_eq!(Color::strikethrough(), Color::style().strikethrough());
# assert_eq!(Color::black(), Color::style().black());
# assert_eq!(Color::red(), Color::style().red());
# assert_eq!(Color::green(), Color::style().green());
# assert_eq!(Color::yellow(), Color::style().yellow());
# assert_eq!(Color::cyan(), Color::style().cyan());
# assert_eq!(Color::white(), Color::style().white());
# assert_eq!(Color::gray(), Color::style().gray());
# let all = Color::style().bold().dim().italic().underline().inverse().strikethrough();
# let _ = all.black().red().green().yellow().blue().magenta().cyan().white().gray().purple().orange();
# let _ = all.bg_black().bg_red().bg_green().bg_yellow().bg_blue().bg_magenta().bg_cyan();
# let _ = all.bg_white().bg_gray().bg_purple().bg_orange().hex("#fff").bg_hex("#000");
```

### Hex Colors

`hex()` and `bg_hex()` take a color with 6 or 3 digits, with or without `#`. A wrong color is
ignored, so the text keeps the color it had:

```rust
# use athenna::prelude::*;
assert_eq!(Color::style().hex("#fff"), Color::style().hex("ffffff"));
assert_eq!(Color::green().hex("nope"), Color::green());
```

## Colors of Logs

Each level of a log has its style:

| Method | Result |
| --- | --- |
| `Color::trace()` | `Color::gray()` |
| `Color::debug()` | `Color::purple()` |
| `Color::info()` | `Color::cyan()` |
| `Color::success()` | `Color::green()` |
| `Color::warn()` | `Color::orange()` |
| `Color::error()` | `Color::red()` |
| `Color::fatal()` | `Color::style().bg_red()` |

You may paint your own messages with them:

```rust
# use athenna::prelude::*;
# assert_eq!(Color::trace(), Color::gray());
# assert_eq!(Color::debug(), Color::purple());
# assert_eq!(Color::info(), Color::cyan());
# assert_eq!(Color::success(), Color::green());
# assert_eq!(Color::warn(), Color::orange());
# assert_eq!(Color::error(), Color::red());
# assert_eq!(Color::fatal(), Color::style().bg_red());
println!("{}", Color::warn().paint("The cache is almost full"));
```

## HTTP Methods and Statuses

`Color::http_method()` paints the method of a request, with a space on each side.
`Color::status_code()` paints a status the same way:

```rust
# use athenna::prelude::*;
let method = Color::http_method("GET");
let status = Color::status_code(404);

println!("{method} /users {status}");
assert_eq!(Color::remove_colors(&method), " GET ");
assert_eq!(Color::remove_colors(&status), " 404 ");
```

Both are bold, on a background that depends on the method or on the status:

| Method | Background |
| --- | --- |
| `GET` | Purple |
| `HEAD`, `OPTIONS` | Cyan |
| `PUT` | Orange |
| `PATCH` | Yellow |
| `POST` | Green |
| `DELETE` | Red |
| Any other | Gray |

| Status | Background |
| --- | --- |
| From 200 to 299 | Green |
| From 300 to 399 | Cyan |
| From 400 to 499 | Orange |
| 500 and above | Red |
| Below 200 | Gray |

`Color::method_style()` gives the style of a method alone, and the method may be in
lowercase:

```rust
# use athenna::prelude::*;
assert_eq!(Color::method_style("get"), Color::style().bg_purple().bold());
# assert_eq!(Color::method_style("GET"), Color::style().bg_purple().bold());
# assert_eq!(Color::method_style("HEAD"), Color::style().bg_cyan().bold());
# assert_eq!(Color::method_style("OPTIONS"), Color::style().bg_cyan().bold());
# assert_eq!(Color::method_style("PUT"), Color::style().bg_orange().bold());
# assert_eq!(Color::method_style("PATCH"), Color::style().bg_yellow().bold());
# assert_eq!(Color::method_style("POST"), Color::style().bg_green().bold());
# assert_eq!(Color::method_style("DELETE"), Color::style().bg_red().bold());
# assert_eq!(Color::method_style("TRACE"), Color::style().bg_gray().bold());
```

So a status is the same as its text painted with the style of its group:

```rust standalone_crate
# use athenna::prelude::*;
Color::set_enabled(true);

# assert_eq!(Color::status_code(200), Color::style().bg_green().bold().paint(" 200 "));
# assert_eq!(Color::status_code(299), Color::style().bg_green().bold().paint(" 299 "));
# assert_eq!(Color::status_code(302), Color::style().bg_cyan().bold().paint(" 302 "));
# assert_eq!(Color::status_code(499), Color::style().bg_orange().bold().paint(" 499 "));
# assert_eq!(Color::status_code(500), Color::style().bg_red().bold().paint(" 500 "));
# assert_eq!(Color::status_code(503), Color::style().bg_red().bold().paint(" 503 "));
# assert_eq!(Color::status_code(101), Color::style().bg_gray().bold().paint(" 101 "));
# assert_eq!(Color::http_method("GET"), Color::method_style("GET").paint(" GET "));
# assert_ne!(Color::status_code(404), Color::style().bg_red().bold().paint(" 404 "));
assert_eq!(
    Color::status_code(404),
    Color::style().bg_orange().bold().paint(" 404 ")
);
```

## Templates

In a long message, you may paint some parts with `Color::apply()`. Write each part as
`({names} text)`, with the names of the methods separated by commas:

```rust
# use athenna::prelude::*;
let message = Color::apply("Run ({yellow,bold} cargo test) again");

println!("{message}");
assert_eq!(Color::remove_colors(&message), "Run cargo test again");
```

The names may be in camel case or in snake case, such as `bgRed` or `bg_red`, and `grey` is
the same as `gray`. An unknown name is ignored. A space must come after the `}`, or the
part stays as it is:

```rust standalone_crate
# use athenna::prelude::*;
Color::set_enabled(true);

assert_eq!(Color::apply("({bgRed} a)"), Color::style().bg_red().paint("a"));
assert_eq!(Color::apply("({bg_red} a)"), Color::style().bg_red().paint("a"));
assert_eq!(Color::apply("({unknown} a)"), "a");
assert_eq!(Color::apply("({yellow}no space)"), "({yellow}no space)");
# assert_eq!(Color::apply("({grey} a)"), Color::gray().paint("a"));
# assert_eq!(
#     Color::apply("Run ({yellow,bold} cargo test) now"),
#     format!("Run {} now", Color::yellow().bold().paint("cargo test"))
# );
```

## Removing Colors

`Color::remove_colors()` removes the colors and styles of a text, such as before you write
it to a file or count its characters. `Color::remove()` does the same:

```rust
# use athenna::prelude::*;
let painted = "\u{1b}[1m\u{1b}[33mDone\u{1b}[39m\u{1b}[22m!";

assert_eq!(Color::remove_colors(painted), "Done!");
assert_eq!(Color::remove(painted), "Done!");
```

It removes the other codes of the terminal too, such as the ones that clear a line:

```rust
# use athenna::prelude::*;
assert_eq!(Color::remove_colors("\u{1b}[2K\u{1b}[1Gline"), "line");
```

## Turning Colors On and Off

The first time something is painted, Athenna decides whether the colors are on. They are on
when the program writes to a terminal, and you may change it with these variables of the
environment:

| Variable | What it does |
| --- | --- |
| `NO_COLOR` | Any value but an empty one turns the colors off |
| `FORCE_COLOR` | Turns the colors on, even out of a terminal. The values `0` and `false` turn them off |

`FORCE_COLOR` wins when both are set. In your code, `Color::enabled()` tells whether the
colors are on, and `Color::set_enabled()` decides for the whole program:

```rust standalone_crate
# use athenna::prelude::*;
Color::set_enabled(false);

assert!(!Color::enabled());
assert_eq!(Color::green().paint("ok"), "ok");

Color::set_enabled(true);

assert!(Color::enabled());
assert_ne!(Color::green().paint("ok"), "ok");
```

> [!NOTE]
> `Color::set_enabled()` changes every thread of the program. In tests, call it in each test
> that needs it, and run them with `cargo nextest run`, so each test has its own process.
