use athenna_common::HttpClient;
use athenna_config::Config;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::ViteConfig;
use crate::{ViteError, hot, program};

/// Render React in the server, so the page arrives with its HTML and `hydrateRoot()` gives
/// it life in the browser.
///
/// The entrypoint is a file of `ssrEntrypoints` of the athenna plugin, in the Vite
/// configuration. It exports functions that receive JSON and return an element:
///
/// ```tsx
/// export function createApp(url: string, props: { name: string }) {
///   return <App url={url} {...props} />
/// }
/// ```
///
/// While you develop, the Vite server renders. With the build, the first render starts the
/// program of `npx vite build --ssr` with Node.js, which stays running for the next ones and
/// starts again if it stops.
///
/// # Examples
///
/// ```no_run
/// use athenna_common::prelude::*;
/// use athenna_view::prelude::*;
/// use athenna_vite::prelude::*;
///
/// # async fn page() -> Result<String> {
/// let element = React::render("createApp", ("/home", json!({ "name": "Ana" }))).await?;
///
/// // In the template: <div id="root">{{{ element }}}</div>
/// let html = View::render("index", json!({ "element": element })).await?;
/// # Ok(html)
/// # }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct React;

/// What the Vite server and the program receive.
#[derive(Debug, Serialize)]
pub(crate) struct Request<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) entrypoint: Option<&'a str>,
    pub(crate) method: &'a str,
    pub(crate) args: Vec<Value>,
}

/// What they answer: one of the two.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Answer {
    pub(crate) html: Option<String>,
    pub(crate) error: Option<String>,
}

impl Answer {
    pub(crate) fn into_html(self, method: &str) -> Result<String, ViteError> {
        self.html.ok_or_else(|| ViteError::Render {
            method: method.into(),
            message: self.error.unwrap_or_else(|| "no HTML came back".into()),
        })
    }
}

impl React {
    /// Call a function of the first entrypoint with its arguments, and give the HTML of the
    /// element that it returns.
    ///
    /// The arguments are a tuple, as `(url, user)`, a list, as `json!([url])`, or `()`. They
    /// go to JavaScript as JSON, so they are never functions.
    ///
    /// # Errors
    ///
    /// When the component fails or takes longer than `vite.ssr.timeout`, or when the program
    /// cannot start, as without a build or without Node.js.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_vite::prelude::*;
    ///
    /// # async fn page() -> Result<(), ViteError> {
    /// let html = React::render("createApp", ("/home",)).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn render(method: &str, arguments: impl Serialize) -> Result<String, ViteError> {
        Self::send(None, method, to_list(method, arguments)?).await
    }

    /// The same as [`React::render()`], with another file of `ssrEntrypoints`.
    ///
    /// # Errors
    ///
    /// The same as [`React::render()`], and when the file is not in `ssrEntrypoints`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use athenna_vite::prelude::*;
    ///
    /// # async fn page() -> Result<(), ViteError> {
    /// let html = React::render_from("resources/app/admin.tsx", "createApp", ()).await?;
    /// # Ok(())
    /// # }
    /// ```
    pub async fn render_from(
        entrypoint: &str,
        method: &str,
        arguments: impl Serialize,
    ) -> Result<String, ViteError> {
        Self::send(Some(entrypoint), method, to_list(method, arguments)?).await
    }

    async fn send(
        entrypoint: Option<&str>,
        method: &str,
        args: Vec<Value>,
    ) -> Result<String, ViteError> {
        let config = Config::get::<ViteConfig>();

        if !config.enabled {
            return Ok(String::new());
        }

        let request = Request {
            entrypoint,
            method,
            args,
        };

        match hot::url(&config) {
            Some(url) => by_server(&config, &url, &request).await,
            None => program::render(&config.ssr, &request).await,
        }
    }
}

async fn by_server(
    config: &ViteConfig,
    url: &str,
    request: &Request<'_>,
) -> Result<String, ViteError> {
    let failed = |reason: String| ViteError::Server {
        url: url.into(),
        reason,
    };
    let response = HttpClient::post(format!("{url}/__athenna/ssr"))
        .body(json!(request))
        .timeout(config.ssr.timeout)
        .throw_http_errors(false)
        .await
        .map_err(|error| failed(error.to_string()))?;

    if !response.ok {
        return Err(failed(format!(
            "it answered {}: update `@athenna/vite`, and list `ssrEntrypoints` in its plugin",
            response.status_code
        )));
    }

    response
        .json::<Answer>()
        .map_err(|error| failed(error.to_string()))?
        .into_html(request.method)
}

fn to_list(method: &str, arguments: impl Serialize) -> Result<Vec<Value>, ViteError> {
    let failed = |reason: &str| ViteError::Arguments {
        method: method.into(),
        reason: reason.into(),
    };

    match serde_json::to_value(arguments) {
        Ok(Value::Array(arguments)) => Ok(arguments),
        Ok(Value::Null) => Ok(Vec::new()),
        Ok(_) => Err(failed("are not a list")),
        Err(_) => Err(failed("cannot be written as JSON")),
    }
}

#[cfg(test)]
mod tests {
    use super::to_list;
    use serde_json::json;

    #[test]
    fn the_arguments_are_a_tuple_a_list_or_nothing() {
        assert_eq!(
            to_list("app", ("/", 1)).unwrap(),
            vec![json!("/"), json!(1)]
        );
        assert_eq!(to_list("app", json!(["/"])).unwrap(), vec![json!("/")]);
        assert!(to_list("app", ()).unwrap().is_empty());
    }

    #[test]
    fn one_value_alone_is_refused_without_its_text() {
        let error = to_list("app", "secret").unwrap_err();

        assert_eq!(error.to_string(), "the arguments of `app` are not a list");
    }
}
