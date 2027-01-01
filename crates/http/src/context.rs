//! The context of a request: what every method, middleware and handler receives.

use std::any::{Any, type_name};
use std::fmt::{self, Debug, Formatter};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use athenna_common::{Exception, Result, Value};
use serde::Serialize;

use crate::dispatch::Link;
use crate::request::Request;
use crate::response::Response;
use crate::schema::{RouteSchema, Untyped, Validated};
use crate::session::Session;

/// The context of a request: its [`Request`], its [`Response`] and its [`Data`].
///
/// A copy is cheap, and every copy is the same request: what one writes in `response`
/// or in `data`, the others read.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
///
/// async fn show(ctx: Context) -> Result<Response> {
///     let id: u64 = ctx.request.param("id")?;
///
///     ctx.response.status(200).send(json!({ "id": id }))
/// }
///
/// // Its parts may be taken apart, too.
/// async fn index(Context { request, response, .. }: Context) -> Result<Response> {
///     response.send(json!({ "path": request.base_url() }))
/// }
///
/// Route::get("/orders/:id", show);
/// Route::get("/orders", index);
/// ```
pub struct Context<S: RouteSchema = Untyped> {
    /// The request.
    pub request: Request<S>,
    /// The response, which the method fills.
    pub response: Response,
    /// The values that the middlewares share with the method, by name.
    pub data: Data,
    /// The session of the user, on a route with the middleware `session`.
    pub session: Session,
    /// What `next()` runs: the middlewares after this one and the method.
    pub(crate) next: Next,
}

impl<S: RouteSchema> Clone for Context<S> {
    fn clone(&self) -> Self {
        Self {
            request: self.request.clone(),
            response: self.response.clone(),
            data: self.data.clone(),
            session: self.session.clone(),
            next: self.next.clone(),
        }
    }
}

impl<S: RouteSchema> Debug for Context<S> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Context")
            .field("request", &self.request)
            .field("response", &self.response)
            .finish_non_exhaustive()
    }
}

impl Context {
    /// Run the rest of the request now, inside a middleware: the middlewares after it and
    /// the method. It comes back when the answer is ready, so the code after it sees the
    /// status and the body, and a scope that it opens covers the method too.
    ///
    /// A middleware that does not call it runs before the method, and the request goes on
    /// when it returns. An error or a panic of the rest is already the answer of the
    /// handler of errors when it comes back, so it returns no error, and an error that the
    /// middleware returns after it takes the place of that answer. The answer it sees is
    /// given, so `status()` and `send()` change nothing after it, and an interceptor changes
    /// the body, but `header()` still writes. It runs the rest only once, and does nothing
    /// after an answer, or outside a middleware.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    /// use athenna_logger::Log;
    /// use std::time::Instant;
    ///
    /// Route::get("/orders", async |ctx: Context| ctx.response.send(json!([]))).middleware(
    ///     async |ctx: Context| -> Result<()> {
    ///         let started = Instant::now();
    ///
    ///         ctx.next().await;
    ///
    ///         let took = started.elapsed().as_millis();
    ///
    ///         ctx.response.header("Server-Timing", format!("app;dur={took}"));
    ///         Log::info(format!("{} in {took} ms", ctx.response.status_code()));
    ///
    ///         Ok(())
    ///     },
    /// );
    /// ```
    pub async fn next(&self) {
        if let Some(link) = &self.next.0 {
            link.run(self.clone()).await;
        }
    }

    /// The same context, with what its `next()` runs.
    pub(crate) fn with_next(&self, next: Next) -> Self {
        Self {
            next,
            ..self.clone()
        }
    }

    /// The context of the method, whose request has the parts of its schema.
    pub(crate) async fn with_schema<S: RouteSchema>(self) -> Result<Context<S>> {
        // A method without a schema has the one of the request already.
        let same = (Arc::clone(&self.request.schema) as Arc<dyn Any + Send + Sync>).downcast();
        let schema = match same {
            Ok(schema) => schema,
            Err(_) => {
                let schema = Arc::new(S::read(&self.request.parts).await?);

                if let Some(validated) = Validated::new(&schema) {
                    // A request is read once, so the slot is empty.
                    let _ = self.request.parts.validated.set(Box::new(validated));
                }

                schema
            }
        };

        Ok(Context {
            request: Request {
                parts: self.request.parts,
                schema,
            },
            response: self.response,
            data: self.data,
            session: self.session,
            next: Next::default(),
        })
    }
}

/// What a middleware runs with `ctx.next()`. The method and every other step have none.
#[derive(Clone, Default)]
pub(crate) struct Next(pub(crate) Option<Arc<Link>>);

/// The context of a request that failed: the same as [`Context`], and the error.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_http::ExceptionHandler;
///
/// struct Handler;
///
/// impl ExceptionHandler for Handler {
///     async fn handle(&self, ctx: ErrorContext) -> Result<Response> {
///         let status = ctx.error.status;
///
///         ctx.response.status(status).send(json!({ "message": ctx.error.message }))
///     }
/// }
/// ```
#[derive(Debug, Clone)]
pub struct ErrorContext {
    /// The request.
    pub request: Request,
    /// The response, which the handler fills.
    pub response: Response,
    /// The values that the middlewares wrote before the error.
    pub data: Data,
    /// The session of the user, on a route with the middleware `session`.
    pub session: Session,
    /// The error.
    pub error: Exception,
}

/// The values of a request, by name: a middleware writes them, and the method reads them.
///
/// A value is `Serialize`, so the log of the request shows it as JSON.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use serde::Serialize;
///
/// #[derive(Serialize)]
/// struct User {
///     name: String,
/// }
///
/// async fn show(ctx: Context) -> Result<Response> {
///     ctx.data.set("user", User { name: "Ana".into() });
///
///     let user = ctx.data.get::<User>("user")?;
///
///     ctx.response.send(json!({ "name": user.name }))
/// }
/// ```
#[derive(Clone, Default)]
pub struct Data {
    // Never shared with the session: a value may keep the request, and the request keeps its
    // session, so neither would be freed.
    entries: Arc<Mutex<Vec<Entry>>>,
}

struct Entry {
    key: String,
    value: Arc<dyn Any + Send + Sync>,
    json: Value,
}

impl Debug for Data {
    /// Only the names, as the values may have a secret.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let entries = self.lock();

        formatter
            .debug_list()
            .entries(entries.iter().map(|entry| &entry.key))
            .finish()
    }
}

impl Data {
    /// Write a value, replacing the one with the same name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let data = Data::default();
    ///
    /// data.set("tenant", "acme".to_string());
    ///
    /// assert!(data.has("tenant"));
    /// ```
    pub fn set<T: Serialize + Send + Sync + 'static>(&self, key: impl Into<String>, value: T) {
        let json = serde_json::to_value(&value).unwrap_or(Value::Null);

        self.insert(key.into(), Arc::new(value), json);
    }

    /// Write a value that is already shared, as one of `Route::data()`.
    pub(crate) fn insert(&self, key: String, value: Arc<dyn Any + Send + Sync>, json: Value) {
        let entry = Entry { key, value, json };
        let mut entries = self.lock();

        match entries.iter_mut().find(|each| each.key == entry.key) {
            Some(each) => *each = entry,
            None => entries.push(entry),
        }
    }

    /// Read a value, of the type it was written with.
    ///
    /// # Errors
    ///
    /// A 500 when there is no value with this name, or when it has another type.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_http::prelude::*;
    ///
    /// let data = Data::default();
    ///
    /// data.set("tenant", "acme".to_string());
    ///
    /// assert_eq!(*data.get::<String>("tenant")?, "acme");
    /// assert!(data.get::<u32>("tenant").is_err());
    /// # Ok::<(), Exception>(())
    /// ```
    pub fn get<T: Send + Sync + 'static>(&self, key: &str) -> Result<Arc<T>> {
        let entries = self.lock();
        let Some(entry) = entries.iter().find(|each| each.key == key) else {
            return Err(Exception::new(format!(
                "The data of the request has no `{key}`."
            )));
        };

        Arc::clone(&entry.value).downcast::<T>().map_err(|_| {
            Exception::new(format!(
                "The data `{key}` of the request is not a `{}`.",
                type_name::<T>()
            ))
        })
    }

    /// Tell if there is a value with this name.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let data = Data::default();
    ///
    /// assert!(!data.has("tenant"));
    /// ```
    pub fn has(&self, key: &str) -> bool {
        self.lock().iter().any(|each| each.key == key)
    }

    /// The values as one JSON object, for the log of the request.
    pub(crate) fn to_json(&self) -> Value {
        self.lock()
            .iter()
            .map(|entry| (entry.key.clone(), entry.json.clone()))
            .collect::<serde_json::Map<_, _>>()
            .into()
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Entry>> {
        self.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The error of a method, as the handler receives it.
pub(crate) fn error_context(ctx: Context, error: Exception) -> ErrorContext {
    ErrorContext {
        request: ctx.request,
        response: ctx.response,
        data: ctx.data,
        session: ctx.session,
        error,
    }
}
