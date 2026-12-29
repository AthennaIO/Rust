use crate::{CommonError, Parser};

/// The units of a size, from the largest. Each one has 1024 of the next.
const UNITS: [(&str, u64); 5] = [
    ("PB", 1 << 50),
    ("TB", 1 << 40),
    ("GB", 1 << 30),
    ("MB", 1 << 20),
    ("KB", 1 << 10),
];

impl Parser {
    /// Write an amount of bytes as a size, such as `1.5MB`. A kilobyte has 1024 bytes.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// assert_eq!(Parser::size_to_byte(1024), "1KB");
    /// assert_eq!(Parser::size_to_byte(1_572_864), "1.5MB");
    /// assert_eq!(Parser::size_to_byte(512), "512B");
    /// ```
    pub fn size_to_byte(bytes: u64) -> String {
        let Some((unit, size)) = UNITS.into_iter().find(|(_, size)| bytes >= *size) else {
            return format!("{bytes}B");
        };
        // Two decimals, and a half is rounded up.
        let hundredths = (bytes as f64 / size as f64 * 100.0).round() / 100.0;

        format!("{hundredths}{unit}")
    }

    /// Read a size, such as `1.5MB` or `512 kb`, as bytes. A number alone is in bytes.
    ///
    /// # Errors
    ///
    /// Fails when the text is not a size, or when the size does not fit in a `u64`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// assert_eq!(Parser::byte_to_size("1KB")?, 1024);
    /// assert_eq!(Parser::byte_to_size("1.5 mb")?, 1_572_864);
    /// assert!(Parser::byte_to_size("1KiB").is_err());
    /// # Ok(())
    /// # }
    /// ```
    pub fn byte_to_size(text: &str) -> Result<u64, CommonError> {
        read_size(text.trim()).ok_or_else(|| CommonError::InvalidSize(text.to_string()))
    }

    /// Write a value as YAML. Needs the `yaml` feature.
    ///
    /// # Errors
    ///
    /// Fails when the value cannot be written as YAML.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// assert_eq!(Parser::object_to_yaml_string(&json!({ "hello": "world" }))?, "hello: world\n");
    /// # Ok(())
    /// # }
    /// ```
    #[cfg(feature = "yaml")]
    pub fn object_to_yaml_string(value: &impl serde::Serialize) -> Result<String, CommonError> {
        serde_saphyr::to_string(value).map_err(|error| invalid("YAML", &error))
    }

    /// Read a YAML text. Needs the `yaml` feature.
    ///
    /// Texts that would use too much memory, such as aliases inside aliases, are refused.
    ///
    /// # Errors
    ///
    /// Fails when the text is not valid YAML, or does not match the expected type.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// let object: Value = Parser::yaml_string_to_object("version: 3")?;
    ///
    /// assert_eq!(object, json!({ "version": 3 }));
    /// # Ok(())
    /// # }
    /// ```
    #[cfg(feature = "yaml")]
    pub fn yaml_string_to_object<T: serde::de::DeserializeOwned>(
        text: &str,
    ) -> Result<T, CommonError> {
        serde_saphyr::from_str(text).map_err(|error| invalid("YAML", &error))
    }

    /// Write a list of objects as CSV, with the keys in the first line. Needs the `csv`
    /// feature.
    ///
    /// The columns are every key, in the order they first appear. Objects inside are
    /// written as `parent.child` columns, and lists as JSON. A key that an item does not
    /// have is empty, and `null` is `null`.
    ///
    /// # Errors
    ///
    /// Fails when the value is not a list of objects.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// let csv = Parser::array_to_csv(&json!([{ "id": 1, "name": "Ana, Lima" }]))?;
    ///
    /// assert_eq!(csv, "id,name\n1,\"Ana, Lima\"");
    /// # Ok(())
    /// # }
    /// ```
    #[cfg(feature = "csv")]
    pub fn array_to_csv(rows: &impl serde::Serialize) -> Result<String, CommonError> {
        csv::write(rows)
    }

    /// Read a CSV text, with the keys in the first line, as a list of objects. Needs the
    /// `csv` feature.
    ///
    /// Each value that is valid JSON is read as JSON, so `1` is a number and `true` is a
    /// boolean. The others are texts.
    ///
    /// # Errors
    ///
    /// Fails when the text is not valid CSV.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// let rows = Parser::csv_to_array("id,name\n1,\"Ana, Lima\"")?;
    ///
    /// assert_eq!(rows, [json!({ "id": 1, "name": "Ana, Lima" })]);
    /// # Ok(())
    /// # }
    /// ```
    #[cfg(feature = "csv")]
    pub fn csv_to_array(text: &str) -> Result<Vec<serde_json::Value>, CommonError> {
        csv::read(text)
    }

    /// Read a CSV one line at a time, as objects, the same as
    /// [`Parser::csv_to_array`]. Needs the `csv` feature.
    ///
    /// Only one line is in memory at a time, so a file of gigabytes uses little memory.
    /// It blocks the thread while it reads: in async code, read it inside
    /// `tokio::task::spawn_blocking`.
    ///
    /// # Errors
    ///
    /// Each line is an error when it is not valid CSV. When the first line is not
    /// valid, it is the only item.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use athenna_common::prelude::*;
    /// # fn main() -> Result<()> {
    /// let file = std::fs::File::open(Path::storage("customers.csv"))?;
    ///
    /// for row in Parser::csv_stream(file) {
    ///     println!("{}", row?["name"]);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    #[cfg(feature = "csv")]
    pub fn csv_stream(
        reader: impl std::io::Read,
    ) -> impl Iterator<Item = Result<serde_json::Value, CommonError>> {
        csv::stream(reader)
    }
}

fn read_size(text: &str) -> Option<u64> {
    let digits = text.find(|character: char| !character.is_ascii_digit() && character != '.');
    let (number, unit) = text.split_at(digits.unwrap_or(text.len()));
    let unit = unit.trim_start().to_ascii_uppercase();
    let is_number = number.starts_with(|character: char| character.is_ascii_digit())
        && number.ends_with(|character: char| character.is_ascii_digit());
    let size = match unit.as_str() {
        "" | "B" => 1,
        unit => UNITS.into_iter().find(|(name, _)| *name == unit)?.1,
    };
    let bytes = (number.parse::<f64>().ok().filter(|_| is_number)? * size as f64).floor();

    (bytes < u64::MAX as f64).then_some(bytes as u64)
}

#[cfg(any(feature = "yaml", feature = "csv"))]
fn invalid(format: &'static str, error: &dyn std::fmt::Display) -> CommonError {
    CommonError::InvalidData {
        format,
        reason: error.to_string(),
    }
}

#[cfg(feature = "csv")]
mod csv {
    use ::csv::StringRecord;
    use serde_json::{Map, Value};

    use super::invalid;
    use crate::CommonError;

    pub(super) fn write(rows: &impl serde::Serialize) -> Result<String, CommonError> {
        let rows = serde_json::to_value(rows).map_err(|error| invalid("CSV", &error))?;
        let not_a_list = || CommonError::InvalidData {
            format: "CSV",
            reason: "expected a list of objects".to_string(),
        };
        let mut flat = Vec::new();

        for row in rows.as_array().ok_or_else(not_a_list)? {
            let mut cells = Map::new();

            flatten("", row.as_object().ok_or_else(not_a_list)?, &mut cells);
            flat.push(cells);
        }

        let mut header: Vec<&String> = Vec::new();

        for key in flat.iter().flat_map(Map::keys) {
            if !header.contains(&key) {
                header.push(key);
            }
        }

        let mut writer = ::csv::WriterBuilder::new()
            .terminator(::csv::Terminator::Any(b'\n'))
            .from_writer(Vec::new());
        let mut write = |cells: Vec<String>| {
            writer
                .write_record(cells)
                .map_err(|error| invalid("CSV", &error))
        };

        write(header.iter().map(|key| (*key).clone()).collect())?;

        for cells in &flat {
            write(
                header
                    .iter()
                    .map(|key| cells.get(*key).map(text).unwrap_or_default())
                    .collect(),
            )?;
        }

        let bytes = writer
            .into_inner()
            .map_err(|error| invalid("CSV", &error))?;
        let csv = String::from_utf8(bytes).map_err(|error| invalid("CSV", &error))?;

        Ok(csv.trim_end_matches('\n').to_string())
    }

    pub(super) fn read(text: &str) -> Result<Vec<Value>, CommonError> {
        stream(text.as_bytes()).collect()
    }

    pub(super) fn stream(
        reader: impl std::io::Read,
    ) -> impl Iterator<Item = Result<Value, CommonError>> {
        let mut reader = ::csv::Reader::from_reader(reader);
        let (header, error) = match reader.headers() {
            Ok(header) => (header.clone(), None),
            Err(error) => (StringRecord::new(), Some(invalid("CSV", &error))),
        };
        let valid = error.is_none();
        let rows =
            reader
                .into_records()
                .take_while(move |_| valid)
                .map(move |record| match record {
                    Ok(record) => Ok(row(&header, &record)),
                    Err(error) => Err(invalid("CSV", &error)),
                });

        error.map(Err).into_iter().chain(rows)
    }

    fn row(header: &StringRecord, record: &StringRecord) -> Value {
        let row: Map<String, Value> = header
            .iter()
            .zip(record.iter())
            .map(|(key, cell)| {
                let value = serde_json::from_str(cell.trim())
                    .unwrap_or_else(|_| Value::String(cell.to_string()));

                (key.to_string(), value)
            })
            .collect();

        Value::Object(row)
    }

    fn flatten(prefix: &str, object: &Map<String, Value>, cells: &mut Map<String, Value>) {
        for (key, value) in object {
            let key = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };

            match value {
                Value::Object(inside) if !inside.is_empty() => flatten(&key, inside, cells),
                _ => {
                    cells.insert(key, value.clone());
                }
            }
        }
    }

    fn text(value: &Value) -> String {
        match value {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        }
    }
}
