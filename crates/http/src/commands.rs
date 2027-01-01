//! The command `route:list`.

use std::io::Write;

use athenna_artisan::{Command, command};
use athenna_common::{Color, Result};

use crate::router::{Route, RouteJson};

/// List the routes of the application: the methods, the path, the name and the method that
/// answers each one.
///
/// `-v` also shows the middlewares, the interceptors and the terminators of each
/// route, in the order they run, the global ones first. `--json` writes the list as JSON,
/// for scripts. `--path` keeps the routes whose path has a text, and `--handler` the ones
/// whose handler has it.
///
/// # Examples
///
/// ```shell
/// cargo artisan route:list
/// cargo artisan route:list -v
/// cargo artisan route:list --path=admin --handler=OrderController
/// cargo artisan route:list --json
/// ```
#[command("route:list", load_app)]
pub struct RouteListCommand {
    /// Show the middlewares, the interceptors and the terminators of each route.
    #[opt(short = 'v')]
    verbose: bool,

    /// Write the routes as JSON.
    #[opt]
    json: bool,

    /// Only the routes whose path has this text, as `admin`.
    #[opt]
    path: Option<String>,

    /// Only the routes whose handler has this text, as `OrderController`.
    #[opt]
    handler: Option<String>,
}

impl Command for RouteListCommand {
    async fn handle(&mut self) -> Result<()> {
        let routes = filter(Route::list(), self.path.as_deref(), self.handler.as_deref());

        // Straight to the terminal, for a script: the channel `console` may be a file.
        if self.json {
            writeln!(std::io::stdout().lock(), "{}", json(&routes)?)?;

            return Ok(());
        }

        self.logger.simple("({bold,green} [ LISTING ROUTES ])\n");

        let mut table = self.logger.table().head(head(self.verbose));

        for route in &routes {
            table = table.row(row(route, self.verbose));
        }

        table.render();

        Ok(())
    }
}

/// The routes whose path has `path` and whose handler has `handler`.
fn filter(routes: Vec<RouteJson>, path: Option<&str>, handler: Option<&str>) -> Vec<RouteJson> {
    routes
        .into_iter()
        .filter(|route| path.is_none_or(|path| route.url.contains(path)))
        .filter(|route| handler.is_none_or(|handler| route.handler.contains(handler)))
        .collect()
}

/// The routes as JSON, with two spaces.
fn json(routes: &[RouteJson]) -> Result<String> {
    Ok(serde_json::to_string_pretty(routes)?)
}

/// The titles of the columns.
fn head(verbose: bool) -> Vec<&'static str> {
    let mut head = vec!["Methods", "Route", "Name", "Handler"];

    if verbose {
        head.extend(["Middlewares", "Interceptors", "Terminators"]);
    }

    head
}

/// The line of a route, with one name in each line of the last three columns.
fn row(route: &RouteJson, verbose: bool) -> Vec<String> {
    let methods: Vec<String> = route.methods.iter().map(|method| paint(method)).collect();
    let mut row = vec![
        methods.join("|"),
        route.url.clone(),
        route
            .name
            .clone()
            .unwrap_or_else(|| "Not defined".to_string()),
        route.handler.clone(),
    ];

    if verbose {
        let record = &route.middlewares;

        row.extend([
            record.middlewares.join("\n"),
            record.interceptors.join("\n"),
            record.terminators.join("\n"),
        ]);
    }

    row
}

/// A method in bold, in its color.
fn paint(method: &str) -> String {
    let style = match method {
        "GET" => Color::purple(),
        "POST" => Color::green(),
        "PUT" => Color::orange(),
        "PATCH" => Color::yellow(),
        "DELETE" => Color::red(),
        "HEAD" | "OPTIONS" | "WS" => Color::cyan(),
        _ => return method.to_string(),
    };

    style.bold().paint(method)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::MiddlewareRecord;

    fn route(url: &str, handler: &str, name: Option<&str>) -> RouteJson {
        RouteJson {
            url: url.to_string(),
            methods: vec!["GET".to_string(), "HEAD".to_string()],
            name: name.map(ToString::to_string),
            handler: handler.to_string(),
            middlewares: MiddlewareRecord {
                middlewares: vec!["session".to_string(), "closure".to_string()],
                interceptors: Vec::new(),
                terminators: vec!["Audit".to_string()],
            },
        }
    }

    fn routes() -> Vec<RouteJson> {
        vec![
            route(
                "/admin/orders",
                "OrderController::index",
                Some("admin.orders"),
            ),
            route("/orders/:id", "OrderController::show", None),
            route("/admin/users", "closure", None),
        ]
    }

    fn urls(routes: &[RouteJson]) -> Vec<&str> {
        routes.iter().map(|route| route.url.as_str()).collect()
    }

    #[test]
    fn the_filters_keep_the_routes_that_have_the_text() {
        assert_eq!(urls(&filter(routes(), None, None)).len(), 3);
        assert_eq!(
            urls(&filter(routes(), Some("admin"), None)),
            ["/admin/orders", "/admin/users"]
        );
        assert_eq!(
            urls(&filter(routes(), None, Some("OrderController"))),
            ["/admin/orders", "/orders/:id"]
        );
        assert_eq!(
            urls(&filter(routes(), Some("admin"), Some("Order"))),
            ["/admin/orders"]
        );
        assert!(filter(routes(), Some("Admin"), None).is_empty());
    }

    #[test]
    fn a_row_shows_the_route_and_its_middlewares_with_verbose() {
        let routes = routes();
        let plain = row(&routes[1], false);

        assert_eq!(Color::remove_colors(&plain[0]), "GET|HEAD");
        assert_eq!(
            plain[1..],
            ["/orders/:id", "Not defined", "OrderController::show"]
        );
        assert_eq!(head(false).len(), plain.len());

        let verbose = row(&routes[0], true);

        assert_eq!(
            verbose[2..],
            [
                "admin.orders",
                "OrderController::index",
                "session\nclosure",
                "",
                "Audit"
            ]
        );
        assert_eq!(head(true).len(), verbose.len());
    }

    #[test]
    fn the_json_has_every_field() {
        let text = json(&routes()[..1]).unwrap_or_default();
        let value: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();

        assert_eq!(value[0]["url"], "/admin/orders");
        assert_eq!(value[0]["name"], "admin.orders");
        assert_eq!(value[0]["handler"], "OrderController::index");
        assert_eq!(value[0]["methods"], serde_json::json!(["GET", "HEAD"]));
        assert_eq!(
            value[0]["middlewares"],
            serde_json::json!({
                "middlewares": ["session", "closure"],
                "interceptors": [],
                "terminators": ["Audit"],
            })
        );
    }
}
