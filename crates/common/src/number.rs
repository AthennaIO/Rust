use crate::random;

/// Work with numbers.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// let ages = [21, 19, 35];
///
/// assert_eq!(Number::get_higher(&ages), Some(35));
/// assert_eq!(Number::average(&[1.0, 2.0]), Some(1.5));
/// ```
pub struct Number;

/// A place on the map, in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coordinate {
    /// From -90, in the south, to 90, in the north.
    pub latitude: f64,
    /// From -180, in the west, to 180, in the east.
    pub longitude: f64,
}

impl Number {
    /// Get the highest number of a list, or `None` when it is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Number::get_higher(&[1, 5, 3]), Some(5));
    /// ```
    pub fn get_higher<T: PartialOrd + Copy>(numbers: &[T]) -> Option<T> {
        numbers
            .iter()
            .copied()
            .reduce(|a, b| if b > a { b } else { a })
    }

    /// Get the lowest number of a list, or `None` when it is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Number::get_lower(&[4, 1, 3]), Some(1));
    /// ```
    pub fn get_lower<T: PartialOrd + Copy>(numbers: &[T]) -> Option<T> {
        numbers
            .iter()
            .copied()
            .reduce(|a, b| if b < a { b } else { a })
    }

    /// Get the distance between two places, in kilometers and in a straight line.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let sao_paulo = Coordinate { latitude: -23.5505, longitude: -46.6333 };
    /// let rio = Coordinate { latitude: -22.9068, longitude: -43.1729 };
    ///
    /// assert_eq!(Number::get_km_radius(sao_paulo, rio).round(), 361.0);
    /// ```
    pub fn get_km_radius(center: Coordinate, point: Coordinate) -> f64 {
        const EARTH_RADIUS: f64 = 6371.0;

        let latitude = (point.latitude - center.latitude).to_radians();
        let longitude = (point.longitude - center.longitude).to_radians();
        let chord = (latitude / 2.0).sin().powi(2)
            + center.latitude.to_radians().cos()
                * point.latitude.to_radians().cos()
                * (longitude / 2.0).sin().powi(2);

        EARTH_RADIUS * 2.0 * chord.sqrt().atan2((1.0 - chord).sqrt())
    }

    /// Join every digit of a text in one number.
    ///
    /// It is `None` when there are no digits, or when the number is too large.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Number::extract_number("+55 (11) 91234-5678"), Some(5511912345678));
    /// ```
    pub fn extract_number(text: &str) -> Option<u64> {
        text.chars()
            .filter(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok()
    }

    /// Get each number of a text. The ones that are too large are left out.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Number::extract_numbers("21 years old, 19 in Foz"), [21, 19]);
    /// ```
    pub fn extract_numbers(text: &str) -> Vec<u64> {
        text.split(|character: char| !character.is_ascii_digit())
            .filter_map(|digits| digits.parse().ok())
            .collect()
    }

    /// Get the average of a list, or `None` when it is empty.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Number::average(&[1.0, 2.0, 3.0]), Some(2.0));
    /// ```
    pub fn average(numbers: &[f64]) -> Option<f64> {
        (!numbers.is_empty()).then(|| numbers.iter().sum::<f64>() / numbers.len() as f64)
    }

    /// Create a random integer between two numbers, including both.
    ///
    /// The order of the two does not matter. It is safe for codes and prizes, because
    /// nobody can predict the next one.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// let dice = Number::random_int(1, 6);
    ///
    /// assert!((1..=6).contains(&dice));
    /// ```
    pub fn random_int(min: i64, max: i64) -> i64 {
        let (min, max) = (min.min(max), min.max(max));
        // Zero means every number, which happens when the two are the farthest apart.
        let amount = max.abs_diff(min).wrapping_add(1);

        min.wrapping_add_unsigned(random::below(amount))
    }
}
