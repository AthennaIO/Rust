use athenna::prelude::*;

/// The images and the script of the theme change with a deploy, so a browser asks again
/// after one day. The files of Vite have a hash and stay for a year.
#[config]
fn http() -> HttpConfig {
    let mut config = HttpConfig::default();

    config.static_files.cache = vec![(
        "/images/*".into(),
        CacheHeaders::new().public().max_age(1.days()),
    )];

    config
}
