# athenna-validator

> Validate and convert input data.

Part of the [Athenna Framework](https://athenna.io). A struct with `#[derive(Validate)]` reads
a JSON value field by field: the type of each field says what it accepts, and
`#[validate(...)]` adds the rules. Every problem is found at once, with the path of its
field, in an error with the status `422`. The same derive writes the JSON Schema of the
struct, so the documentation of an API shows the rules that it checks.

```rust
use athenna_common::prelude::*;
use athenna_validator::prelude::*;

/// A new user.
#[derive(Debug, Validate)]
#[serde(rename_all = "camelCase")]
pub struct CreateUser {
    /// The name shown in the profile.
    #[validate(trim, min_length(2), max_length(60))]
    pub name: String,

    #[validate(email)]
    pub email: String,

    pub age: Option<u8>,

    #[validate(max_length(10), each(uuid))]
    pub tag_ids: Vec<String>,
}

let user = CreateUser::validate(json!({ "name": "Ana", "email": "ana@example.com", "tagIds": [] })).await?;
```

## Installation

Install only this crate:

```toml
[dependencies]
athenna-validator = "0.1"
```

Or use it through `athenna-framework`, which gathers every package:

```toml
[dependencies]
athenna-framework = { version = "0.1", features = ["validator"] }
```
