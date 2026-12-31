# Lists

> **TL;DR** The prelude adds a few methods to every list: `unique()`, `group_by()`,
> `key_by()`, `random()` and `shuffle()`. For everything else, use the ones of Rust.

- [Introduction](#introduction)
- [Available Methods](#available-methods)
- [Unique Items](#unique-items)
- [Groups and Keys](#groups-and-keys)
- [Random Items](#random-items)
- [Everything Else Comes From Rust](#everything-else-comes-from-rust)

## Introduction

The `Vec`, the slices and the iterators of Rust already do most of what you need with a
list. Athenna adds the few methods they don't have, on every `Vec`, array and slice. The
prelude brings them:

```rust
use athenna::prelude::*;

let tags = vec!["rust", "web", "rust"];

assert_eq!(tags.unique(), ["rust", "web"]);
assert!(tags.random().is_some());
```

The methods come from the trait `List`. The prelude imports only its methods, so the name
`List` stays free for your own types.

## Available Methods

| Method | What it does |
| --- | --- |
| `unique()` | The items without the repeated ones, in the order they first appear |
| `unique_by(key)` | The items without the ones that repeat a key, in the order they first appear |
| `group_by(key)` | The items in groups that share a key |
| `key_by(key)` | The items by a key, such as their id. When two have the same key, the last one wins |
| `random()` | One of the items, chosen at random, or `None` when the list is empty |
| `shuffle()` | Puts the items in a random order |

`key` is a closure that receives a reference to an item and returns its key. `unique()`,
`unique_by()`, `group_by()` and `key_by()` clone the items they return, so the list stays
as it was.

## Unique Items

`unique()` keeps the first of each item, in the order they appear:

```rust
# use athenna::prelude::*;
let numbers = vec![3, 1, 3, 2, 1];

assert_eq!(numbers.unique(), [3, 1, 2]);
```

`unique()` needs items that can be hashed, so a list of `f64` does not have it. Use
`unique_by()` with the bits of each number instead:

```rust
# use athenna::prelude::*;
let prices: Vec<f64> = vec![9.9, 5.0, 9.9];

assert_eq!(prices.unique_by(|price| price.to_bits()), [9.9, 5.0]);
```

`unique_by()` compares a key instead of the whole item, such as one user for each city:

```rust
# use athenna::prelude::*;
let users = vec![
    json!({ "name": "Ana", "city": "Lima" }),
    json!({ "name": "Bia", "city": "Lima" }),
    json!({ "name": "Caio", "city": "Quito" }),
];

let one_per_city = users.unique_by(|user| user["city"].to_string());

assert_eq!(one_per_city.len(), 2);
assert_eq!(one_per_city[0]["name"], "Ana");
assert_eq!(one_per_city[1]["name"], "Caio");
```

## Groups and Keys

`group_by()` puts the items in groups that share a key. The groups keep the order in which
their keys first appear:

```rust
# use athenna::prelude::*;
let users = vec![
    json!({ "id": 1, "name": "Ana", "role": "admin" }),
    json!({ "id": 2, "name": "Bia", "role": "user" }),
    json!({ "id": 3, "name": "Caio", "role": "admin" }),
];

let roles = users.group_by(|user| user["role"].as_str().unwrap_or_default().to_string());

assert_eq!(roles.keys().collect::<Vec<_>>(), ["admin", "user"]);
assert_eq!(roles["admin"].len(), 2);
assert_eq!(roles["user"][0]["name"], "Bia");
```

`key_by()` gives each item by its key, such as the id, so you may find one without going
through the list:

```rust
# use athenna::prelude::*;
# let users = vec![
#     json!({ "id": 1, "name": "Ana", "role": "admin" }),
#     json!({ "id": 2, "name": "Bia", "role": "user" }),
#     json!({ "id": 3, "name": "Caio", "role": "admin" }),
# ];
let by_id = users.key_by(|user| user["id"].as_u64().unwrap_or_default());

assert_eq!(by_id[&3]["name"], "Caio");
```

When two items have the same key, the last one wins:

```rust
# use athenna::prelude::*;
let users = vec![
    json!({ "id": 1, "name": "Ana" }),
    json!({ "id": 1, "name": "Bia" }),
];

let by_id = users.key_by(|user| user["id"].as_u64().unwrap_or_default());

assert_eq!(by_id.len(), 1);
assert_eq!(by_id[&1]["name"], "Bia");
```

Both return an `IndexMap`, a map that keeps the order of its keys and reads like a
`HashMap`. To write its type, import it from `athenna::common`:

```rust
# use athenna::prelude::*;
use athenna::common::IndexMap;

let cities = vec!["Lima", "Quito", "Lima"];
let groups: IndexMap<usize, Vec<&str>> = cities.group_by(|city| city.len());

assert_eq!(groups[&4], ["Lima", "Lima"]);
assert_eq!(groups[&5], ["Quito"]);
```

## Random Items

`random()` chooses one item, and `shuffle()` puts all of them in a random order. Both use
the random generator of the operating system, and every item has the same chance:

```rust
# use athenna::prelude::*;
let colors = ["red", "green", "blue"];
let color = colors.random();

assert!(color.is_some_and(|color| colors.contains(color)));
assert_eq!(Vec::<u8>::new().random(), None);

let mut deck = vec![1, 2, 3, 4];

deck.shuffle();

assert_eq!(deck.len(), 4);
assert!(deck.contains(&3));
```

`random()` returns a reference to the item, and `shuffle()` changes the list itself, so the
list must be `mut`.

## Everything Else Comes From Rust

For the rest, use the methods of Rust:

| Method | What it does |
| --- | --- |
| `.iter().map()` | Changes each item, or reads one field of each |
| `.iter().filter()` | Keeps the items that match |
| `.first()`, `.last()`, `.iter().find()` | Finds one item |
| `.sort_by_key()` | Sorts by a field. Wrap the key in `std::cmp::Reverse` for the opposite order |
| `.iter().sum()`, `.iter().min()`, `.iter().max()`, `.len()` | Sums, finds the smallest and the largest, and counts |
| `.contains()`, `.iter().all()`, `.iter().any()` | Checks the items |
| `.chunks(size)` | Splits the list in parts of the same size |
| `.iter().rev()`, `.concat()`, `.iter().zip()`, `.iter().take()`, `.iter().skip()` | Reverses, flattens, pairs, takes and skips |
| `.into_iter().partition()` | Splits the list in the items that match and the ones that don't |

Here are some of them on a list of ages:

```rust
# use athenna::prelude::*;
use std::cmp::Reverse;

let mut ages = vec![21, 35, 19];

ages.sort_by_key(|age| Reverse(*age));

assert_eq!(ages, [35, 21, 19]);
assert_eq!(ages.iter().sum::<i32>(), 75);
assert_eq!(ages.iter().max(), Some(&35));
assert_eq!(ages.chunks(2).collect::<Vec<_>>(), [&[35, 21][..], &[19][..]]);
# assert_eq!(ages.first(), Some(&35));
# assert_eq!(ages.iter().find(|age| **age < 30), Some(&21));
# assert_eq!(ages.iter().filter(|age| **age > 20).count(), 2);
# assert!(ages.contains(&19) && ages.iter().all(|age| *age > 0) && ages.iter().any(|age| *age > 30));
# assert_eq!(vec![vec![1], vec![2, 3]].concat(), [1, 2, 3]);
# assert_eq!(ages.iter().rev().take(1).collect::<Vec<_>>(), [&19]);
# assert_eq!(ages.iter().skip(2).zip([1]).count(), 1);

let (adults, young): (Vec<i32>, Vec<i32>) = ages.into_iter().partition(|age| *age >= 21);

assert_eq!(adults, [35, 21]);
assert_eq!(young, [19]);
```

For the average of a list, use `Number::average()`, in [Numbers](numbers.md). To return a
long list one page at a time, with its numbers and links, see [Pagination](pagination.md).
