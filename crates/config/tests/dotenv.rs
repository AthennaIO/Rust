//! The reader of `.env` files must read them as dotenv 16, which the Node.js version
//! uses. `fixtures/dotenv/cases.json` is what dotenv 16.6.1 read from `cases.env`.

use athenna_config::__private::parse_dotenv;

#[test]
fn reads_a_file_as_dotenv_of_node() {
    let text = include_str!("fixtures/dotenv/cases.env");
    let expected: Vec<(String, String)> =
        serde_json::from_str(include_str!("fixtures/dotenv/cases.json")).unwrap();
    let mut read = parse_dotenv(text);

    read.sort();

    assert_eq!(read, expected);
}

#[test]
fn keeps_the_values_that_dotenvy_breaks() {
    let read = parse_dotenv("PASSWORD=pa$word\nPRICE=a$$b\nPHONE=+00 0000 0000\nEND=abc$");

    assert_eq!(
        read,
        [
            ("PASSWORD".to_string(), "pa$word".to_string()),
            ("PRICE".to_string(), "a$$b".to_string()),
            ("PHONE".to_string(), "+00 0000 0000".to_string()),
            ("END".to_string(), "abc$".to_string()),
        ]
    );
}
