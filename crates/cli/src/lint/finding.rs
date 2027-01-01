//! What a rule found, and the rules that exist.

use serde::Serialize;

/// A rule, by the name that a project writes to turn it off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Rule {
    FileTooLong,
    FunctionTooLong,
    BusyFunction,
    TooManyArguments,
    NestedTooDeep,
    CommentTooLong,
    DocTooLong,
    CommentWithHistory,
    CommentDivider,
    CommentedCode,
    MixedLanguage,
    EnvOutsideConfig,
    QueryInController,
    CatchAllFile,
    TestWithoutAssert,
    IgnoredTest,
    IgnoredError,
    RepeatedFunction,
    UnfinishedCode,
    AllowWithoutReason,
}

impl Rule {
    pub(crate) const ALL: [Self; 20] = [
        Self::FileTooLong,
        Self::FunctionTooLong,
        Self::BusyFunction,
        Self::TooManyArguments,
        Self::NestedTooDeep,
        Self::CommentTooLong,
        Self::DocTooLong,
        Self::CommentWithHistory,
        Self::CommentDivider,
        Self::CommentedCode,
        Self::MixedLanguage,
        Self::EnvOutsideConfig,
        Self::QueryInController,
        Self::CatchAllFile,
        Self::TestWithoutAssert,
        Self::IgnoredTest,
        Self::IgnoredError,
        Self::RepeatedFunction,
        Self::UnfinishedCode,
        Self::AllowWithoutReason,
    ];

    /// The name in the settings, in the baseline and in `athenna-allow`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::FileTooLong => "file_too_long",
            Self::FunctionTooLong => "function_too_long",
            Self::BusyFunction => "busy_function",
            Self::TooManyArguments => "too_many_arguments",
            Self::NestedTooDeep => "nested_too_deep",
            Self::CommentTooLong => "comment_too_long",
            Self::DocTooLong => "doc_too_long",
            Self::CommentWithHistory => "comment_with_history",
            Self::CommentDivider => "comment_divider",
            Self::CommentedCode => "commented_code",
            Self::MixedLanguage => "mixed_language",
            Self::EnvOutsideConfig => "env_outside_config",
            Self::QueryInController => "query_in_controller",
            Self::CatchAllFile => "catch_all_file",
            Self::TestWithoutAssert => "test_without_assert",
            Self::IgnoredTest => "ignored_test",
            Self::IgnoredError => "ignored_error",
            Self::RepeatedFunction => "repeated_function",
            Self::UnfinishedCode => "unfinished_code",
            Self::AllowWithoutReason => "allow_without_reason",
        }
    }

    pub(crate) fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|rule| rule.name() == name)
    }

    /// What to do about it, shown once under the findings of the rule.
    pub(crate) fn help(self) -> &'static str {
        match self {
            Self::FileTooLong => {
                "Move a whole subject to its own file. Do not cut it in `part_1` and `part_2`."
            }
            Self::FunctionTooLong => {
                "Move out a part that has a name and a use of its own. When it really is one thing, say why in an `athenna-allow`."
            }
            Self::BusyFunction => {
                "Only look at it: it is long and decides a lot. Split it when a part has a use of its own, and never just to have fewer lines."
            }
            Self::TooManyArguments => {
                "Receive a struct, whose fields have names where it is called."
            }
            Self::NestedTooDeep => {
                "Return early, or move the inner part out when it has a name of its own."
            }
            Self::CommentTooLong => {
                "Keep only the reason that the code cannot show. A better name often replaces the rest."
            }
            Self::DocTooLong => {
                "Keep what it does, when to use it, when it fails and the example. Move the rest to the guide. A project that documents a library can turn this rule off."
            }
            Self::CommentWithHistory => {
                "The date, the task and the story go in the commit. Keep the rule, or delete the comment."
            }
            Self::CommentDivider => {
                "Delete the line. When a file needs sections, it needs to be two files."
            }
            Self::CommentedCode => "Delete it: Git keeps the old code.",
            Self::MixedLanguage => {
                "Use the language of the project. A word of the business may go in `glossary`, and a text for the customer goes in `resources/`."
            }
            Self::EnvOutsideConfig => {
                "Read the variable in a struct of `src/config`, and use `Config::get` here."
            }
            Self::QueryInController => {
                "Move it to a service. The controller reads the request, calls the service and answers."
            }
            Self::CatchAllFile => "Name the file after what it does, as `money.rs`.",
            Self::TestWithoutAssert => {
                "Check the result. A test that checks nothing always passes."
            }
            Self::IgnoredTest => {
                "Fix it, or write why: `#[ignore = \"needs the sandbox of the bank\"]`."
            }
            Self::IgnoredError => {
                "Return it with `?`, or write it in the log. When it does not matter, say why in a comment above."
            }
            Self::RepeatedFunction => "Keep one and call it from both places.",
            Self::UnfinishedCode => "Finish it, or return an error that says what is missing.",
            Self::AllowWithoutReason => {
                "Write why: `// athenna-allow rule_name: the reason`, or `#[allow(..., reason = \"...\")]`."
            }
        }
    }

    /// Whether it only asks somebody to look, and never fails.
    pub(crate) fn is_hint(self) -> bool {
        self == Self::BusyFunction
    }

    /// Whether it is about the file, and not about a place in it.
    pub(crate) fn is_of_file(self) -> bool {
        matches!(self, Self::FileTooLong | Self::CatchAllFile)
    }
}

/// A problem in a place of the project.
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Finding {
    pub(crate) rule: Rule,
    pub(crate) file: String,
    pub(crate) line: usize,
    pub(crate) message: String,
}
