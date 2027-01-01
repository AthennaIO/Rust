//! The skills of `athenna agents`, so `cargo test --doc` compiles their examples. As with the
//! guide, a published crate never compiles this module.

#[cfg(all(feature = "http", feature = "postgres", feature = "test"))]
#[doc = include_str!("../../cli/skills/athenna-code-placement/SKILL.md")]
pub struct CodePlacement;

#[cfg(all(feature = "http", feature = "postgres", feature = "test"))]
#[doc = include_str!("../../cli/skills/athenna-record-access/SKILL.md")]
pub struct RecordAccess;

#[cfg(all(feature = "http", feature = "postgres", feature = "test"))]
#[doc = include_str!("../../cli/skills/athenna-responses/SKILL.md")]
pub struct Responses;

#[cfg(all(feature = "http", feature = "postgres", feature = "test"))]
#[doc = include_str!("../../cli/skills/athenna-system-design/same-time.md")]
pub struct SameTime;

#[cfg(all(feature = "http", feature = "postgres", feature = "test"))]
#[doc = include_str!("../../cli/skills/athenna-testing/SKILL.md")]
pub struct Testing;

#[cfg(all(feature = "http", feature = "postgres", feature = "test"))]
#[doc = include_str!("../../cli/skills/athenna-validation/SKILL.md")]
pub struct Validation;
