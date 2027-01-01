# validator

> Check and convert the data that enters the application.

- Crate: `athenna-validator`, with the derives of `athenna-validator-macros`
- In Rust: a derive of its own, and schemars for the JSON Schema
- Depends on: [common](common.md), [config](config.md)
- Guide: [Validation](../../crates/validator/guide/validation.md)

## Decisions

- A struct is the schema (approved on 2026-12-26). `#[derive(Validate)]` reads a JSON value field by field, with the rules of `#[validate(...)]`, and `CreateUser::validate(data).await?` returns the struct or every error at once. The struct may live above the controller or inside the function that uses it.
- The derive is our own, not garde nor validator: they check the struct after serde, so a wrong type stops at the first error, without its rule nor its field, and they have no async rules nor transforms.
- The type of a field is its first rule: `String`, the numbers, `bool`, an enum with `#[derive(Enum)]`, `Vec<T>`, `HashMap<String, T>`, `Value` and another struct with `#[derive(Validate)]`. Any other type that serde reads works too, as a date of any crate, with one error for the whole field.
- The numbers accept a text with a number, as `"42"`, and `bool` accepts `true`, `1`, `"1"`, `"true"` and `"on"`, and their opposites, because a query string only has texts. An empty text and `true` are not numbers.
- `Option<T>` accepts a missing field and `null`. `Sometimes<Option<T>>` keeps them apart, for a `PATCH`: `Missing`, `Present(None)` and `Present(Some(value))`. `#[validate(nullable)]` on an `Option<T>` accepts `null`, but not a missing field.
- The rules have names in `snake_case` and run in the order they are written: `trim`, `max_length(255)`, `email`. The `rule` of an error has the same name, as `max_length` and `array.max_length`, and so do the keys of `validator.messages`, the values of a message, as `{{ other_field }}`, and the operator `not_in` of `required_when` (decided on 2027-01-01). A field stops at its first error, unless `bail(false)`. `each(...)` holds the rules of each item of a list or of a map.
- `parse = function` changes the value before the rules. There is no `transform()`: the type of the field converts (approved on 2026-12-26).
- A failure is `ValidationError`: status 422, code `E_VALIDATION_ERROR`, message `Validation failure`, and in `details` one `{ message, rule, field }` for each error, with `index` for an item of a list (decided on 2026-12-26). `ValidationError::field(field, message).rule(rule)` creates one by hand.
- A rule that fails for another reason, as a database that is down, returns its own error, not a 422.
- Each rule has a message in English, with `{{ field }}`. `validator.messages`, in the section `ValidatorConfig`, replaces them by rule (`required`) or by field and rule (`email.required`).
- A field of a file, as the `UploadedFile` of `http`, takes `file`, `image`, `mimes(..)`, `extensions(..)`, `min_kilobytes(n)` and `max_kilobytes(n)` (added on 2026-12-29, in part 4 of `http`, as Laravel for Rust). On a `Vec`, they check each file, and one file sent without `[]` is a list of one. `image` and `mimes` read the bytes of the file, so a CSV never passes `mimes("csv")`, and `extensions(..)` reads only its name. Their messages are `file`, `image`, `mimes`, `extensions`, `min_kilobytes` and `max_kilobytes`. The type of a file implements the hidden `File` trait, and is read only in its own request.
- A rule of the project implements `ValidationRule<T>` and is used with `#[validate(use(Slug))]`, on a field or on the whole struct. It is async, so it may read a database. Nothing is registered.
- The fields that the struct does not have are ignored. `#[validate(deny_unknown_fields)]` refuses them, and a field with `#[validate(unknown)]` receives them.
- The names of the fields are the ones written in Rust (decided on 2026-12-26). `#[serde(rename_all = "camelCase")]` on a struct, or `#[serde(rename = "...")]` on a field, changes them, and the errors and the docs follow.
- `#[derive(Validate)]` also writes the JSON Schema of the struct, from the same rules, so the docs and the validation come from one place (decided on 2026-12-26). `#[derive(Schema)]` writes only the schema, for the types that leave the application, as the responses. Both implement `JsonSchema` of schemars, so other crates read them. `///` gives the description, `example = ...` an example and `default = ...` a default.
- `Password` is a field of a form that prints `***` and has no JSON (from `crypt`, 2026-12-24). `Hash::make(password.expose())` hashes it.
- Approved on 2026-12-26, after the first build:
  - The example of a field goes in `#[validate(example = ...)]`, next to its rules. `#[schema(example = ...)]` is only for `#[derive(Schema)]`, which has no `#[validate]`.
  - `url` also accepts a URL with no scheme, as `example.com`, so its schema has no `format`. `ana@example.com`, `//example.com` and `javascript:...` fail.
  - `alpha` and `alpha_numeric` accept the letters of any language, and the sizes count characters.
  - `regex` uses the crate `regex`: `\d`, `\w`, `\s` and `\b` are Unicode, and lookarounds and backreferences do not compile.
  - A `ValidationError` keeps the first 100 problems.
  - A field with a default fails with `required` when it comes as `null`: the default only fills a missing field.
  - `confirmed` looks for `<name>_confirmation` in the case of the struct: `passwordConfirmation` with `rename_all = "camelCase"`. The schema lists that field, required only when the field is never missing nor `null`, and `deny_unknown_fields` accepts it.
  - `Validate` does not accept generic structs, as `Bulk<T>`: the derive picks how to read each field from its type, and `T` has none yet. `Schema` does, for the responses, and names them as `Single_for_User`.
  - The schema shows the limits of the value after the transforms, as Zod and Pydantic do: a field with `trim` and `max_length(10)` shows `maxLength: 10`. A JSON Schema cannot say "after removing the spaces", so a text with spaces around may pass one and fail the other.
  - `Field::report` has no `meta`. How a rule receives data of the request is decided with `unique` in `database`.
  - `activeUrl`, `normalizeEmail`, `normalizeUrl` and the options of `email` and `url` are left out. `validateKeys` of a map is a `use(Rule)` on the map, and a tuple or a union is a type that serde reads. The rules of dates come with the crate of dates, in `database`.

## Security

- A struct only receives the fields it declares, so a client cannot fill a field that the form does not have.
- No text nor list has a maximum size without a rule. The size of the whole body is a limit of `http`.
- A `ValidationError` keeps the first 100 problems, so a list of thousands of wrong items does not make an answer thousands of times larger than the data.
- `distinct` checks a list in one pass, with the JSON of each item in a set.
- The patterns of `regex()` run in linear time, so a slow input cannot block them, and an invalid pattern does not compile.
- `Password` never reaches a log nor a JSON, and no message has the value of a field.

## Performance and memory

- The rules are compiled with the struct: a pattern is built once, and nothing is created for each request.
- A valid input creates no error nor message, and the messages of the config are only read when a field fails.
- The path of a field of a struct is not copied: only the keys of maps are. A nested struct is one boxed future, so a struct may contain itself.
