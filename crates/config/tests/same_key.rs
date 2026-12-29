//! Two sections with the same key stop the boot.

use athenna_config::prelude::*;

mod first {
    use athenna_config::prelude::*;

    #[section("same")]
    pub(crate) struct Same {
        #[default]
        pub(crate) name: String,
    }
}

mod second {
    use athenna_config::prelude::*;

    #[section("same")]
    pub(crate) struct Same {
        #[default]
        pub(crate) name: String,
    }
}

#[test]
fn two_sections_with_the_same_key_stop_the_boot() {
    let error = Config::load().unwrap_err();

    assert_eq!(
        error.to_string(),
        "the environment is invalid:\n  - two sections use the key `same`"
    );
    assert_eq!(Config::get::<first::Same>().name, "");
    assert_eq!(Config::get::<second::Same>().name, "");
}
