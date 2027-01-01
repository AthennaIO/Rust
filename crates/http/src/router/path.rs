//! The paths of the routes, and the search of the route of a request.
//!
//! A fixed part comes before a parameter, and a parameter before `*`. When a way ends
//! without a route, the search goes back and tries the next one.

use percent_encoding::percent_decode_str;
use smallvec::SmallVec;

/// One part of a path, between two `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Piece {
    Fixed(String),
    Param,
    Wildcard,
}

/// A path of a route, read.
#[derive(Debug, Clone)]
pub(crate) struct Pattern {
    pieces: Vec<Piece>,
    /// The names of the parameters, in order. `*` is the name of the wildcard.
    pub(crate) names: Vec<String>,
}

/// Join the prefixes and the path of a route, as `/v1` + `/orders/` = `/v1/orders`.
pub(crate) fn join(prefixes: &[String], path: &str) -> String {
    let path = trim(path);
    let prefix: String = prefixes
        .iter()
        .map(|prefix| trim(prefix))
        .filter(|prefix| prefix != "/")
        .collect();

    match (prefix.is_empty(), path == "/") {
        (true, _) => path,
        (false, true) => prefix,
        (false, false) => format!("{prefix}{path}"),
    }
}

/// `orders/` becomes `/orders`, and `*` becomes `/*`.
fn trim(path: &str) -> String {
    let path = path.trim();

    if path == "/" || path.is_empty() {
        return "/".to_string();
    }

    format!("/{}", path.trim_start_matches('/').trim_end_matches('/'))
}

impl Pattern {
    /// Read a path, as `/orders/:id` or `/files/*`.
    pub(crate) fn parse(path: &str) -> Result<Self, String> {
        let Some(rest) = path.strip_prefix('/') else {
            return Err(format!("the path `{path}` must start with `/`"));
        };
        let segments: Vec<&str> = rest.split('/').collect();
        let mut pieces = Vec::with_capacity(segments.len());
        let mut names = Vec::new();

        for (index, segment) in segments.iter().enumerate() {
            let last = index + 1 == segments.len();

            if segment.is_empty() && segments.len() > 1 {
                return Err(format!("the path `{path}` has an empty part, as in `//`"));
            }

            if *segment == "*" {
                if !last {
                    return Err(format!("`*` must be the last part of the path `{path}`"));
                }

                names.push("*".to_string());
                pieces.push(Piece::Wildcard);
                continue;
            }

            if let Some(name) = segment.strip_prefix(':') {
                if name.is_empty()
                    || !name
                        .chars()
                        .all(|char| char.is_ascii_alphanumeric() || char == '_')
                {
                    return Err(format!(
                        "the parameter `{segment}` of the path `{path}` must be a whole part with a name of letters, numbers and `_`, as `/orders/:order_id`"
                    ));
                }

                if names.iter().any(|each| each == name) {
                    return Err(format!(
                        "the path `{path}` has the parameter `:{name}` twice"
                    ));
                }

                names.push(name.to_string());
                pieces.push(Piece::Param);
                continue;
            }

            if segment.contains([':', '*', '?', '(', ')']) {
                return Err(format!(
                    "the part `{segment}` of the path `{path}` mixes text with `:`, `*`, `?` or `(`: a parameter or `*` is a whole part"
                ));
            }

            pieces.push(Piece::Fixed((*segment).to_string()));
        }

        Ok(Self { pieces, names })
    }
}

/// The parts of a path that its parameters take, few as a rule.
type Captures = SmallVec<[Capture; 4]>;

/// How many parts a path may have without a list of them.
const SHORT: usize = 8;

/// The routes of one method, as a tree of the parts of their paths.
#[derive(Debug, Default)]
pub(crate) struct Tree {
    /// In the order of their texts, to search in halves: it costs less than a hash.
    fixed: Vec<(String, Tree)>,
    param: Option<Box<Tree>>,
    wildcard: Option<usize>,
    route: Option<usize>,
}

/// What a request has in the place of a parameter or of `*`.
#[derive(Debug, Clone, Copy)]
enum Capture {
    One(usize),
    Rest(usize),
}

/// The route of a request and the values of its parameters, in the order of its names.
#[derive(Debug)]
pub(crate) struct Found {
    pub(crate) route: usize,
    pub(crate) values: SmallVec<[String; 2]>,
}

/// Why no route was found.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Miss {
    /// No route has this path.
    NotFound,
    /// A part of the path is not valid percent encoding, as `%zz`.
    BadUrl,
}

impl Tree {
    /// Add a route. With another route of the same shape, its index is the error.
    pub(crate) fn insert(&mut self, pattern: &Pattern, route: usize) -> Result<(), usize> {
        let mut node = self;

        for piece in &pattern.pieces {
            node = match piece {
                Piece::Fixed(text) => {
                    let at = match node.fixed.binary_search_by(|(each, _)| each.cmp(text)) {
                        Ok(at) => at,
                        Err(at) => {
                            node.fixed.insert(at, (text.clone(), Tree::default()));
                            at
                        }
                    };

                    &mut node.fixed[at].1
                }
                Piece::Param => node.param.get_or_insert_with(Box::default),
                Piece::Wildcard => {
                    return match node.wildcard {
                        Some(other) => Err(other),
                        None => {
                            node.wildcard = Some(route);
                            Ok(())
                        }
                    };
                }
            };
        }

        match node.route {
            Some(other) => Err(other),
            None => {
                node.route = Some(route);
                Ok(())
            }
        }
    }

    /// Find the route of a path, as `/orders/7`, without the query.
    pub(crate) fn find(&self, path: &str) -> Result<Found, Miss> {
        // Most paths are short and have nothing to decode, so they need no list.
        if !path.contains('%') {
            let mut short = [""; SHORT];
            let mut parts = path.strip_prefix('/').unwrap_or(path).split('/');
            let count = short
                .iter_mut()
                .zip(&mut parts)
                .map(|(place, part)| *place = part)
                .count();

            if parts.next().is_none() {
                return self.route_of(&short[..count]);
            }
        }

        self.route_of(&decoded(path)?)
    }

    fn route_of<T: AsRef<str>>(&self, segments: &[T]) -> Result<Found, Miss> {
        let mut captures = Captures::new();
        let route = self
            .search(segments, 0, &mut captures)
            .ok_or(Miss::NotFound)?;
        let values = captures
            .into_iter()
            .map(|capture| match capture {
                Capture::One(at) => segments[at].as_ref().to_string(),
                Capture::Rest(at) => {
                    let rest: Vec<&str> = segments[at..].iter().map(AsRef::as_ref).collect();

                    rest.join("/")
                }
            })
            .collect();

        Ok(Found { route, values })
    }

    fn search<T: AsRef<str>>(
        &self,
        segments: &[T],
        at: usize,
        captures: &mut Captures,
    ) -> Option<usize> {
        let Some(segment) = segments.get(at) else {
            return self.route;
        };

        if let Some(found) = self
            .fixed
            .binary_search_by(|(text, _)| text.as_str().cmp(segment.as_ref()))
            .ok()
            .and_then(|found| self.fixed[found].1.search(segments, at + 1, captures))
        {
            return Some(found);
        }

        if let Some(child) = &self.param {
            captures.push(Capture::One(at));

            if let Some(found) = child.search(segments, at + 1, captures) {
                return Some(found);
            }

            captures.pop();
        }

        self.wildcard.inspect(|_| captures.push(Capture::Rest(at)))
    }
}

/// Each `%` is followed by two hexadecimal digits.
fn valid_escapes(segment: &str) -> bool {
    let bytes = segment.as_bytes();

    bytes.iter().enumerate().all(|(index, byte)| {
        *byte != b'%'
            || (bytes.get(index + 1).is_some_and(u8::is_ascii_hexdigit)
                && bytes.get(index + 2).is_some_and(u8::is_ascii_hexdigit))
    })
}

/// The parts of a path, decoded, as `/teams/a%20b` gives `teams` and `a b`.
pub(crate) fn decoded(path: &str) -> Result<Vec<std::borrow::Cow<'_, str>>, Miss> {
    let rest = path.strip_prefix('/').unwrap_or(path);
    let mut segments = Vec::new();

    for segment in rest.split('/') {
        let decoded = percent_decode_str(segment)
            .decode_utf8()
            .map_err(|_| Miss::BadUrl)?;

        if segment.contains('%') && !valid_escapes(segment) {
            return Err(Miss::BadUrl);
        }

        segments.push(decoded);
    }

    Ok(segments)
}

#[cfg(test)]
mod tests {
    use super::{Miss, Pattern, Tree, join};

    /// The answers expected for these routes and paths.
    fn route(routes: &[&str], path: &str) -> Result<(String, Vec<(String, String)>), Miss> {
        let mut tree = Tree::default();
        let patterns: Vec<Pattern> = routes
            .iter()
            .map(|each| Pattern::parse(each).unwrap())
            .collect();

        for (index, pattern) in patterns.iter().enumerate() {
            tree.insert(pattern, index).unwrap();
        }

        let found = tree.find(path)?;
        let names = &patterns[found.route].names;

        Ok((
            routes[found.route].to_string(),
            names.iter().cloned().zip(found.values).collect(),
        ))
    }

    fn found(
        route: &str,
        params: &[(&str, &str)],
    ) -> Result<(String, Vec<(String, String)>), Miss> {
        Ok((
            route.to_string(),
            params
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
        ))
    }

    #[test]
    fn a_wildcard_alone_takes_the_root_too() {
        assert_eq!(route(&["/*"], "/"), found("/*", &[("*", "")]));
        assert_eq!(route(&["/*"], "/a"), found("/*", &[("*", "a")]));
        assert_eq!(route(&["/*"], "/a/b/c"), found("/*", &[("*", "a/b/c")]));
    }

    #[test]
    fn a_wildcard_needs_the_slash_before_it() {
        assert_eq!(route(&["/a/*"], "/a"), Err(Miss::NotFound));
        assert_eq!(route(&["/a/*"], "/a/"), found("/a/*", &[("*", "")]));
        assert_eq!(route(&["/a/*"], "/a/x/y"), found("/a/*", &[("*", "x/y")]));
    }

    #[test]
    fn a_fixed_part_comes_before_a_parameter_and_a_parameter_before_a_wildcard() {
        let routes = ["/users/new", "/users/:id", "/users/*"];

        assert_eq!(route(&routes, "/users/new"), found("/users/new", &[]));
        assert_eq!(
            route(&routes, "/users/7"),
            found("/users/:id", &[("id", "7")])
        );
        assert_eq!(
            route(&routes, "/users/7/x"),
            found("/users/*", &[("*", "7/x")])
        );
    }

    #[test]
    fn parameters_in_the_same_place_may_have_other_names() {
        let routes = ["/users/:id", "/users/:slug/posts"];

        assert_eq!(
            route(&routes, "/users/7"),
            found("/users/:id", &[("id", "7")])
        );
        assert_eq!(
            route(&routes, "/users/ana/posts"),
            found("/users/:slug/posts", &[("slug", "ana")])
        );
    }

    #[test]
    fn two_routes_of_the_same_shape_conflict() {
        let mut tree = Tree::default();

        tree.insert(&Pattern::parse("/users/:id").unwrap(), 0)
            .unwrap();

        assert_eq!(
            tree.insert(&Pattern::parse("/users/:slug").unwrap(), 1),
            Err(0)
        );
        assert_eq!(
            tree.insert(&Pattern::parse("/users/:id").unwrap(), 2),
            Err(0)
        );
    }

    #[test]
    fn the_last_slash_matters_and_the_case_too() {
        assert_eq!(route(&["/users"], "/users/"), Err(Miss::NotFound));
        assert_eq!(route(&["/Users"], "/users"), Err(Miss::NotFound));
        assert_eq!(route(&["/a/b"], "//a/b"), Err(Miss::NotFound));
        assert_eq!(route(&["/a/b"], "/a//b"), Err(Miss::NotFound));
    }

    #[test]
    fn a_parameter_may_be_empty() {
        assert_eq!(
            route(&["/users/:id"], "/users/"),
            found("/users/:id", &[("id", "")])
        );
    }

    #[test]
    fn the_search_goes_back_when_a_way_ends_without_a_route() {
        let routes = ["/a/b/c", "/a/:x"];

        assert_eq!(route(&routes, "/a/b"), found("/a/:x", &[("x", "b")]));
        assert_eq!(route(&routes, "/a/b/c"), found("/a/b/c", &[]));

        let routes = ["/a/bc", "/a/:x"];

        assert_eq!(route(&routes, "/a/b"), found("/a/:x", &[("x", "b")]));
        assert_eq!(route(&routes, "/a/bcd"), found("/a/:x", &[("x", "bcd")]));
        assert_eq!(route(&routes, "/a/bc"), found("/a/bc", &[]));

        let routes = ["/a/:x/edit", "/a/new/:y"];

        assert_eq!(
            route(&routes, "/a/new/edit"),
            found("/a/new/:y", &[("y", "edit")])
        );
    }

    #[test]
    fn the_path_is_decoded_part_by_part() {
        let routes = ["/files/:name", "/static/x"];

        assert_eq!(
            route(&routes, "/files/a%20b"),
            found("/files/:name", &[("name", "a b")])
        );
        assert_eq!(
            route(&routes, "/files/a%2Fb"),
            found("/files/:name", &[("name", "a/b")])
        );
        assert_eq!(
            route(&routes, "/files/%E2%82%AC"),
            found("/files/:name", &[("name", "€")])
        );
        assert_eq!(route(&routes, "/stat%69c/x"), found("/static/x", &[]));
        assert_eq!(
            route(&["/files/*"], "/files/a%20b/c%2Fd"),
            found("/files/*", &[("*", "a b/c/d")])
        );
    }

    #[test]
    fn a_wrong_escape_is_a_bad_url() {
        assert_eq!(route(&["/files/:name"], "/files/%zz"), Err(Miss::BadUrl));
        assert_eq!(route(&["/files/:name"], "/files/%ff"), Err(Miss::BadUrl));
    }

    #[test]
    fn the_root_and_the_wildcard_live_together() {
        let routes = ["/*", "/"];

        assert_eq!(route(&routes, "/"), found("/", &[]));
        assert_eq!(route(&routes, "/x"), found("/*", &[("*", "x")]));
    }

    #[test]
    fn a_path_that_cannot_be_read_says_why() {
        assert!(
            Pattern::parse("/date/:year-:month")
                .unwrap_err()
                .contains("whole part")
        );
        assert!(
            Pattern::parse("/users/:id?")
                .unwrap_err()
                .contains("whole part")
        );
        assert!(
            Pattern::parse("/files/*/x")
                .unwrap_err()
                .contains("last part")
        );
        assert!(
            Pattern::parse("/a/:id/b/:id")
                .unwrap_err()
                .contains("twice")
        );
        assert!(Pattern::parse("/a//b").unwrap_err().contains("empty part"));
        assert!(
            Pattern::parse("/files/a*")
                .unwrap_err()
                .contains("whole part")
        );
    }

    #[test]
    fn the_prefixes_join_with_one_slash_between_them() {
        assert_eq!(join(&[], "/"), "/");
        assert_eq!(join(&[], "orders/"), "/orders");
        assert_eq!(join(&[], "*"), "/*");
        assert_eq!(join(&["v1".into()], "/"), "/v1");
        assert_eq!(
            join(&["/api/".into(), "v1".into()], "orders"),
            "/api/v1/orders"
        );
        assert_eq!(join(&["/".into()], "/orders"), "/orders");
    }
}
