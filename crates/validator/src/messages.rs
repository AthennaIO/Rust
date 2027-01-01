//! The default message of each rule, in English.

/// The message of a rule that the config does not change.
pub(crate) fn default(rule: &str) -> &'static str {
    match rule {
        "required" => "The {{ field }} field must be defined",
        "object" => "The {{ field }} field must be an object",
        "string" => "The {{ field }} field must be a string",
        "email" => "The {{ field }} field must be a valid email address",
        "regex" => "The {{ field }} field format is invalid",
        "ascii" => "The {{ field }} field must only contain ASCII characters",
        "jwt" => "The {{ field }} field must be a valid JWT token",
        "coordinates" => "The {{ field }} field must contain latitude and longitude coordinates",
        "url" => "The {{ field }} field must be a valid URL",
        "alpha" => "The {{ field }} field must contain only letters",
        "alpha_numeric" => "The {{ field }} field must contain only letters and numbers",
        "min_length" => "The {{ field }} field must have at least {{ min }} characters",
        "max_length" => "The {{ field }} field must not be greater than {{ max }} characters",
        "fixed_length" => "The {{ field }} field must be {{ size }} characters long",
        "confirmed" => "The {{ field }} field and {{ other_field }} field must be the same",
        "ends_with" => "The {{ field }} field must end with {{ substring }}",
        "starts_with" => "The {{ field }} field must start with {{ substring }}",
        "same_as" => "The {{ field }} field and {{ other_field }} field must be the same",
        "not_same_as" => "The {{ field }} field and {{ other_field }} field must be different",
        "in" | "not_in" | "enum" => "The selected {{ field }} is invalid",
        "number.in" => "The selected {{ field }} is not in {{ values }}",
        "ip_address" => "The {{ field }} field must be a valid IP address",
        "uuid" => "The {{ field }} field must be a valid UUID",
        "hex_code" => "The {{ field }} field must be a valid hex color code",
        "file" => "The {{ field }} field must be a file",
        "image" => "The {{ field }} field must be an image",
        "mimes" => "The {{ field }} field must be a file of type: {{ types }}",
        "extensions" => {
            "The {{ field }} field must have one of the following extensions: {{ extensions }}"
        }
        "min_kilobytes" => "The {{ field }} field must be at least {{ min }} kilobytes",
        "max_kilobytes" => "The {{ field }} field must not be greater than {{ max }} kilobytes",
        "boolean" => "The value must be a boolean",
        "number" => "The {{ field }} field must be a number",
        "min" => "The {{ field }} field must be at least {{ min }}",
        "max" => "The {{ field }} field must not be greater than {{ max }}",
        "range" => "The {{ field }} field must be between {{ min }} and {{ max }}",
        "positive" => "The {{ field }} field must be positive",
        "negative" => "The {{ field }} field must be negative",
        "decimal" => "The {{ field }} field must have {{ digits }} decimal places",
        "without_decimals" => "The {{ field }} field must be an integer",
        "accepted" => "The {{ field }} field must be accepted",
        "literal" => "The {{ field }} field must be {{ expected_value }}",
        "array" => "The {{ field }} field must be an array",
        "array.min_length" | "record.min_length" => {
            "The {{ field }} field must have at least {{ min }} items"
        }
        "array.max_length" | "record.max_length" => {
            "The {{ field }} field must not have more than {{ max }} items"
        }
        "array.fixed_length" | "record.fixed_length" => {
            "The {{ field }} field must contain {{ size }} items"
        }
        "not_empty" => "The {{ field }} field must not be empty",
        "distinct" => "The {{ field }} field has duplicate values",
        "record" => "The {{ field }} field must be an object",
        "unknown" => "The {{ field }} field is not allowed",
        _ => "The {{ field }} field is invalid",
    }
}

/// Put the values in the `{{ name }}` of a message. A name without a value stays.
pub(crate) fn fill(message: &str, value_of: impl Fn(&str) -> Option<String>) -> String {
    let mut text = String::with_capacity(message.len());
    let mut rest = message;

    while let Some(start) = rest.find("{{") {
        let Some(length) = rest[start..].find("}}") else {
            break;
        };

        let name = rest[start + 2..start + length].trim();

        text.push_str(&rest[..start]);

        match value_of(name) {
            Some(value) => text.push_str(&value),
            None => text.push_str(&rest[start..start + length + 2]),
        }

        rest = &rest[start + length + 2..];
    }

    text.push_str(rest);
    text
}
