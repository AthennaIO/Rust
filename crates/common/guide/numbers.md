# Numbers

> **TL;DR** `Number` finds the highest, the lowest and the average of a list, takes the
> numbers out of a text, and creates random integers that nobody can predict. `Coordinate`
> gives the distance between two places.

- [Introduction](#introduction)
- [Available Methods](#available-methods)
- [Highest, Lowest and Average](#highest-lowest-and-average)
- [Numbers Inside a Text](#numbers-inside-a-text)
- [Random Integers](#random-integers)
- [Distances Between Places](#distances-between-places)

## Introduction

`Number` gathers helpers for lists of numbers, for the numbers inside a text, and for the
distance between two places. The prelude imports it, with `Coordinate`:

```rust
use athenna::prelude::*;

let ages = [21, 19, 35];

assert_eq!(Number::get_higher(&ages), Some(35));
assert_eq!(Number::extract_number("(555) 123-4567"), Some(5551234567));
```

## Available Methods

| Method | Result |
| --- | --- |
| `Number::get_higher(&[1, 5, 3])` | `Some(5)` |
| `Number::get_lower(&[4, 1, 3])` | `Some(1)` |
| `Number::average(&[1.0, 2.0, 3.0, 6.0])` | `Some(3.0)` |
| `Number::extract_number("(555) 123-4567")` | `Some(5551234567)` |
| `Number::extract_numbers("21 years old, 19 in Lima")` | `[21, 19]` |
| `Number::random_int(1, 6)` | A number from 1 to 6 |
| `Number::get_km_radius(sao_paulo, rio)` | `361.0`, rounded, in kilometers |

For example, to roll a die:

```rust
# use athenna::prelude::*;
# assert_eq!(Number::get_higher(&[1, 5, 3]), Some(5));
# assert_eq!(Number::get_lower(&[4, 1, 3]), Some(1));
# assert_eq!(Number::average(&[1.0, 2.0, 3.0, 6.0]), Some(3.0));
# assert_eq!(Number::extract_number("(555) 123-4567"), Some(5551234567));
# assert_eq!(Number::extract_numbers("21 years old, 19 in Lima"), [21, 19]);
# assert!((1..=6).contains(&Number::random_int(1, 6)));
# let sao_paulo = Coordinate { latitude: -23.5505, longitude: -46.6333 };
# let rio = Coordinate { latitude: -22.9068, longitude: -43.1729 };
# assert_eq!(Number::get_km_radius(sao_paulo, rio).round(), 361.0);
let dice = Number::random_int(1, 6);

assert!((1..=6).contains(&dice));
```

## Highest, Lowest and Average

`get_higher()` and `get_lower()` work with any number that can be compared, such as `i32`,
`u64` or `f64`. On an empty list, they return `None`:

```rust
# use athenna::prelude::*;
let prices = [19.9, 5.5, 12.0];

assert_eq!(Number::get_higher(&prices), Some(19.9));
assert_eq!(Number::get_lower(&prices), Some(5.5));
assert_eq!(Number::get_higher::<i32>(&[]), None);
```

`average()` takes a list of `f64`, and it is `None` when the list is empty. For integers,
convert them first:

```rust
# use athenna::prelude::*;
let ages: Vec<f64> = [21, 19, 35].into_iter().map(f64::from).collect();

assert_eq!(Number::average(&ages), Some(25.0));
assert_eq!(Number::average(&[]), None);
```

## Numbers Inside a Text

`extract_number()` joins every digit of a text in one number, which helps with a phone
number or a document typed with symbols. It is `None` when there are no digits, or when the
number does not fit in a `u64`. `extract_numbers()` gives each number apart:

```rust
# use athenna::prelude::*;
let text = "21 years old, living in Lima for 19 years";

assert_eq!(Number::extract_number(text), Some(2119));
assert_eq!(Number::extract_numbers(text), [21, 19]);
assert_eq!(Number::extract_number("no digits"), None);
assert_eq!(Number::extract_number(&"9".repeat(30)), None);
```

Only digits count, so a sign or a decimal point splits a number, and
`Number::extract_numbers("-1.5")` is `[1, 5]`. A number too large for a `u64` is left out:

```rust
# use athenna::prelude::*;
assert_eq!(Number::extract_numbers("-1.5"), [1, 5]);
assert_eq!(Number::extract_numbers(&format!("7 {}", "9".repeat(30))), [7]);
```

## Random Integers

`random_int()` creates an integer between two numbers, including both. The order of the two
does not matter. Nobody can predict the next one, so it is safe for codes and prizes:

```rust
# use athenna::prelude::*;
let prize = Number::random_int(1, 100);

assert!((1..=100).contains(&prize));
assert!((1..=3).contains(&Number::random_int(3, 1)));
assert_eq!(Number::random_int(7, 7), 7);
```

It takes and returns an `i64`, so it works with negative numbers too.

## Distances Between Places

A `Coordinate` is a place on the map, in degrees:

| Field | Means |
| --- | --- |
| `latitude` | From -90, in the south, to 90, in the north |
| `longitude` | From -180, in the west, to 180, in the east |

`get_km_radius()` gives the distance between two places, in kilometers and in a straight
line. The way by road is longer:

```rust
# use athenna::prelude::*;
let sao_paulo = Coordinate { latitude: -23.5505, longitude: -46.6333 };
let rio = Coordinate { latitude: -22.9068, longitude: -43.1729 };

assert_eq!(Number::get_km_radius(sao_paulo, rio).round(), 361.0);
assert_eq!(Number::get_km_radius(rio, rio), 0.0);
```

You may use it to find what is near a user, such as the stores within 400 kilometers:

```rust
# use athenna::prelude::*;
let user = Coordinate { latitude: -23.5505, longitude: -46.6333 };
let stores = [
    ("Rio", Coordinate { latitude: -22.9068, longitude: -43.1729 }),
    ("Lima", Coordinate { latitude: -12.0464, longitude: -77.0428 }),
];

let near: Vec<_> = stores
    .iter()
    .filter(|(_, place)| Number::get_km_radius(user, *place) < 400.0)
    .map(|(name, _)| *name)
    .collect();

assert_eq!(near, ["Rio"]);
```
