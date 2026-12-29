//! The numbers of the templates, written and read as JavaScript does.

/// A number of a template: an integer stays exact, as an id above 2^53.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Number {
    /// An integer that came from the data or from a literal.
    Int(i64),
    /// Any other number, as `1.5`, `NaN` or `Infinity`.
    Float(f64),
}

impl Number {
    /// The number as a `f64`, for arithmetic.
    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn float(self) -> f64 {
        match self {
            Number::Int(value) => value as f64,
            Number::Float(value) => value,
        }
    }

    /// A number from a `f64`, as an integer when it is one that `f64` keeps exact.
    #[allow(clippy::cast_possible_truncation)]
    pub(crate) fn from_float(value: f64) -> Number {
        const LIMIT: f64 = 9_007_199_254_740_992.0;

        if value.fract() == 0.0
            && value.abs() <= LIMIT
            && !(value == 0.0 && value.is_sign_negative())
        {
            Number::Int(value as i64)
        } else {
            Number::Float(value)
        }
    }

    /// The text of the number, as `String(number)` writes it.
    pub(crate) fn to_js_string(self) -> String {
        match self {
            Number::Int(value) => value.to_string(),
            Number::Float(value) => float_to_string(value),
        }
    }

    /// Two numbers are the same, as `===` compares them.
    pub(crate) fn same(self, other: Number) -> bool {
        match (self, other) {
            (Number::Int(left), Number::Int(right)) => left == right,
            #[allow(clippy::float_cmp)]
            _ => self.float() == other.float(),
        }
    }
}

/// Write a `f64` as JavaScript does: `1e+21`, `1e-7`, `0.30000000000000004`.
pub(crate) fn float_to_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }

    if value.is_infinite() {
        return if value > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }

    if value == 0.0 {
        return "0".into();
    }

    // `{:e}` writes the shortest digits that read back as the same number.
    let scientific = format!("{:e}", value.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let exponent: i64 = exponent.parse().unwrap_or(0);
    let count = i64::try_from(digits.len()).unwrap_or(i64::MAX);
    let point = exponent + 1;
    let sign = if value < 0.0 { "-" } else { "" };

    let text = if count <= point && point <= 21 {
        format!(
            "{digits}{}",
            "0".repeat(usize::try_from(point - count).unwrap_or(0))
        )
    } else if 0 < point && point <= 21 {
        let (whole, fraction) = digits.split_at(usize::try_from(point).unwrap_or(0));

        format!("{whole}.{fraction}")
    } else if -6 < point && point <= 0 {
        format!(
            "0.{}{digits}",
            "0".repeat(usize::try_from(-point).unwrap_or(0))
        )
    } else {
        let (first, rest) = digits.split_at(1);
        let exponent = point - 1;
        let sign = if exponent < 0 { '-' } else { '+' };
        let rest = if rest.is_empty() {
            String::new()
        } else {
            format!(".{rest}")
        };

        format!("{first}{rest}e{sign}{}", exponent.abs())
    };

    format!("{sign}{text}")
}

/// Read a text as `Number(text)` does: `""` is 0, `" 42 "` is 42, `"4a"` is `NaN`.
pub(crate) fn parse_js_number(text: &str) -> f64 {
    let text = text.trim_matches(is_js_space);

    if text.is_empty() {
        return 0.0;
    }

    match text {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }

    for (prefix, radix) in [
        ("0x", 16),
        ("0X", 16),
        ("0o", 8),
        ("0O", 8),
        ("0b", 2),
        ("0B", 2),
    ] {
        if let Some(digits) = text.strip_prefix(prefix) {
            return parse_radix(digits, radix);
        }
    }

    if is_decimal(text) {
        text.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// Whitespace and line terminators of JavaScript. `U+0085` is whitespace only for Rust.
pub(crate) fn is_js_space(char: char) -> bool {
    (char.is_whitespace() && char != '\u{85}') || char == '\u{feff}'
}

/// Digits of a base, as the `0x` of `0xff`. Any other character gives `NaN`.
fn parse_radix(digits: &str, radix: u32) -> f64 {
    if digits.is_empty() {
        return f64::NAN;
    }

    let mut value = 0.0;

    for char in digits.chars() {
        let Some(digit) = char.to_digit(radix) else {
            return f64::NAN;
        };

        value = value * f64::from(radix) + f64::from(digit);
    }

    value
}

/// `[+-]` digits, an optional point and an optional exponent, as JavaScript accepts.
fn is_decimal(text: &str) -> bool {
    let text = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (number, exponent) = match text.find(['e', 'E']) {
        Some(index) => (&text[..index], Some(&text[index + 1..])),
        None => (text, None),
    };
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    let digits = |part: &str| part.chars().all(|char| char.is_ascii_digit());

    let number_ok = digits(whole) && digits(fraction) && !(whole.is_empty() && fraction.is_empty());
    let exponent_ok = exponent.is_none_or(|exponent| {
        let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);

        !exponent.is_empty() && digits(exponent)
    });

    number_ok && exponent_ok
}

/// `number.toFixed(digits)`, which rounds a tie up, as `(2.5).toFixed(0)` is `3`.
pub(crate) fn to_fixed(value: f64, digits: usize) -> String {
    if !value.is_finite() || value.abs() >= 1e21 {
        return float_to_string(value);
    }

    let negative = value < 0.0;
    let magnitude = value.abs();
    let mut text = format!("{magnitude:.digits$}");

    // `format!` rounds an exact tie to even, `toFixed` to the larger number.
    let exact = format!("{magnitude:.precision$}", precision = digits + 40);
    let tail = exact.split_once('.').map_or("", |(_, fraction)| fraction);
    let tail = tail.get(digits..).unwrap_or("");

    if tail.starts_with('5') && tail[1..].chars().all(|char| char == '0') {
        let step = 10f64.powi(i32::try_from(digits).unwrap_or(0));
        let up = ((magnitude * step).floor() + 1.0) / step;

        text = format!("{up:.digits$}");
    }

    let zero = text.chars().all(|char| char == '0' || char == '.');

    if negative && !zero {
        format!("-{text}")
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_numbers_as_javascript() {
        let cases = [
            (0.0, "0"),
            (-0.0, "0"),
            (1.5, "1.5"),
            (1e21, "1e+21"),
            (1e-7, "1e-7"),
            (123_456_789_012.0, "123456789012"),
            (0.1 + 0.2, "0.30000000000000004"),
            (10.0 / 3.0, "3.3333333333333335"),
            (f64::INFINITY, "Infinity"),
            (f64::NAN, "NaN"),
            (0.000_001, "0.000001"),
            (-2.5e-10, "-2.5e-10"),
            (1.234e25, "1.234e+25"),
        ];

        for (value, text) in cases {
            assert_eq!(float_to_string(value), text, "{value}");
        }
    }

    #[test]
    fn reads_numbers_as_javascript() {
        assert!((parse_js_number(" 42 ") - 42.0).abs() < f64::EPSILON);
        assert!(parse_js_number("").abs() < f64::EPSILON);
        assert!((parse_js_number("0x1F") - 31.0).abs() < f64::EPSILON);
        assert!((parse_js_number("1e3") - 1000.0).abs() < f64::EPSILON);
        assert!((parse_js_number(".5") - 0.5).abs() < f64::EPSILON);
        assert!(parse_js_number("4a").is_nan());
        assert!(parse_js_number("inf").is_nan());
        assert!(parse_js_number("NaN").is_nan());
        assert!(parse_js_number("Infinity").is_infinite());
    }

    #[test]
    fn rounds_as_to_fixed() {
        assert_eq!(to_fixed(1.005, 2), "1.00");
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(-2.5, 0), "-3");
        assert_eq!(to_fixed(0.125, 2), "0.13");
        assert_eq!(to_fixed(-0.0, 2), "0.00");
        assert_eq!(to_fixed(1234.5678, 1), "1234.6");
    }
}
