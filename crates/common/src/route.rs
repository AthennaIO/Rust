//! Helpers to read the parts of a route, such as `/users/:id?page=1`.

use indexmap::IndexMap;

use crate::error::CommonError;
use crate::url::decode;

/// Helpers to read the parameters and the query of a route, such as `/users/:id?page=1`.
///
/// # Examples
///
/// ```
/// # use athenna_common::Route;
/// let params = Route::get_params_value("/users/:id", "/users/1")?;
///
/// assert_eq!(params["id"], "1");
/// # Ok::<(), athenna_common::CommonError>(())
/// ```
pub struct Route;

impl Route {
    /// The query of a route, with its `?`. `None` when it has no query.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::Route;
    /// assert_eq!(Route::get_query_string("/users?page=1&limit=10"), Some("?page=1&limit=10"));
    /// assert_eq!(Route::get_query_string("/users"), None);
    /// ```
    pub fn get_query_string(route: &str) -> Option<&str> {
        route.find('?').map(|start| &route[start..])
    }

    /// The route without its query.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::Route;
    /// assert_eq!(Route::remove_query_params("/users?page=1"), "/users");
    /// ```
    pub fn remove_query_params(route: &str) -> &str {
        route.find('?').map_or(route, |start| &route[..start])
    }

    /// The values of the query of a route, by name.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::Route;
    /// let query = Route::get_query_params_value("/users?page=1&name=Ana+Lima");
    ///
    /// assert_eq!(query["page"], "1");
    /// assert_eq!(query["name"], "Ana Lima");
    /// ```
    pub fn get_query_params_value(route: &str) -> IndexMap<String, String> {
        let Some(query) = Self::get_query_string(route) else {
            return IndexMap::new();
        };
        let crate::Value::Object(values) = crate::Parser::form_data_to_json(query) else {
            return IndexMap::new();
        };

        values
            .into_iter()
            .map(|(name, value)| match value {
                crate::Value::String(value) => (name, value),
                value => (name, value.to_string()),
            })
            .collect()
    }

    /// The names of the query of a route.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::Route;
    /// assert_eq!(Route::get_query_params_name("/users?page=1&limit=10"), ["page", "limit"]);
    /// ```
    pub fn get_query_params_name(route: &str) -> Vec<String> {
        let Some(query) = Self::get_query_string(route) else {
            return Vec::new();
        };

        query[1..]
            .split('&')
            .map(|pair| decode_or_keep(pair.split('=').next().unwrap_or_default()))
            .collect()
    }

    /// The values of the `:params` of a route, read from a path with the same number of
    /// parts. The parts without `:` are not compared.
    ///
    /// # Errors
    ///
    /// [`CommonError::RouteMatch`] when the path does not have the parts of the route.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::Route;
    /// let params = Route::get_params_value("/users/:id/posts/:post", "/users/1/posts/2")?;
    ///
    /// assert_eq!(params["id"], "1");
    /// assert_eq!(params["post"], "2");
    /// assert!(Route::get_params_value("/users/:id", "/users").is_err());
    /// # Ok::<(), athenna_common::CommonError>(())
    /// ```
    pub fn get_params_value(
        route: &str,
        path: &str,
    ) -> Result<IndexMap<String, String>, CommonError> {
        let route = Self::remove_query_params(route);
        let names: Vec<&str> = route.split('/').collect();
        let values: Vec<&str> = Self::remove_query_params(path).split('/').collect();

        if names.len() != values.len() {
            return Err(CommonError::RouteMatch(route.to_string()));
        }

        Ok(names
            .iter()
            .zip(values)
            .filter_map(|(name, value)| {
                let name = name.strip_prefix(':')?;

                Some((decode_or_keep(name), decode_or_keep(value)))
            })
            .collect())
    }

    /// The names of the `:params` of a route.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::Route;
    /// assert_eq!(Route::get_params_name("/users/:id/posts/:post?page=1"), ["id", "post"]);
    /// ```
    pub fn get_params_name(route: &str) -> Vec<String> {
        Self::remove_query_params(route)
            .split('/')
            .filter_map(|part| part.strip_prefix(':'))
            .map(decode_or_keep)
            .collect()
    }

    /// Something that checks if a path is of a route: each `:param` takes letters,
    /// numbers, `_` and `-`, and the other parts must be the same.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::Route;
    /// let matcher = Route::create_matcher("/users/:id");
    ///
    /// assert!(matcher.is_match("/users/1"));
    /// assert!(!matcher.is_match("/users/1/posts"));
    /// ```
    pub fn create_matcher(route: &str) -> RouteMatcher {
        let parts = Self::remove_query_params(route)
            .split('/')
            .filter(|part| !part.is_empty())
            .map(|part| match part.strip_prefix(':') {
                Some(_) => Part::Param,
                None => Part::Text(part.to_string()),
            })
            .collect();

        RouteMatcher { parts }
    }
}

/// Checks if a path is of a route. See [`Route::create_matcher`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteMatcher {
    parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Param,
    Text(String),
}

impl RouteMatcher {
    /// Check if a path is of the route, as `/users/1` of `/users/:id`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use athenna_common::Route;
    /// let matcher = Route::create_matcher("/");
    ///
    /// assert!(matcher.is_match("/"));
    /// assert!(!matcher.is_match("/users"));
    /// ```
    pub fn is_match(&self, path: &str) -> bool {
        if self.parts.is_empty() {
            return path == "/";
        }

        let Some(path) = path.strip_prefix('/') else {
            return false;
        };
        let values: Vec<&str> = path.split('/').collect();

        values.len() == self.parts.len()
            && self
                .parts
                .iter()
                .zip(values)
                .all(|(part, value)| match part {
                    Part::Param => {
                        !value.is_empty()
                            && value.bytes().all(|byte| {
                                byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')
                            })
                    }
                    Part::Text(text) => text == value,
                })
    }
}

/// Decode a part of a route, or keep it as it is when it is not valid.
fn decode_or_keep(text: &str) -> String {
    decode(text).unwrap_or_else(|| text.to_string())
}
