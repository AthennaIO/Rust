//! HTTP server, routes, controllers and middlewares.
//!
//! This crate is part of the [Athenna Framework](https://athenna.io).
//!
//! | Item | What it does |
//! | --- | --- |
//! | [`Route`] | Create the routes, their groups and their resources |
//! | [`controller`] | Make a struct a controller, whose methods answer the routes |
//! | [`Context`] | What each method receives: the [`Request`], the [`Response`] and the [`Data`] |
//! | [`Server`] | Listen for requests and stop |
//! | [`HttpKernel`] | Register the handler of errors |
//! | [`TestRequest`] | Send requests to the routes in the tests, with the feature `testing` |
//!
//! # Examples
//!
//! ```
//! use athenna_common::prelude::*;
//! use athenna_http::prelude::*;
//!
//! #[controller]
//! pub struct OrderController;
//!
//! impl OrderController {
//!     pub async fn show(&self, ctx: Context) -> Result<Response> {
//!         let id: u64 = ctx.request.param("id")?;
//!
//!         if id == 0 {
//!             return Err(NotFoundException::new("The order was not found."));
//!         }
//!
//!         ctx.response.send(json!({ "id": id }))
//!     }
//! }
//!
//! Route::get("/orders/:id", OrderController::show);
//! ```

#![cfg_attr(docsrs, feature(doc_cfg))]

mod answers;
mod body;
#[cfg(feature = "artisan")]
mod commands;
mod config;
mod context;
mod cookie;
mod cors;
mod csrf;
mod dispatch;
mod exception_handler;
mod exceptions;
mod filters;
mod forms;
mod handler;
mod helmet;
mod json;
#[cfg(feature = "aws-lambda")]
mod lambda;
mod middleware;
mod openapi;
mod rate_limit;
#[cfg(feature = "validator")]
mod reader;
mod request;
mod response;
mod router;
mod schema;
mod server;
mod session;
mod static_files;
mod stream;

/// Server-sent events: an [`EventStream`](sse::EventStream) answer, the
/// [`Event`](sse::Event)s it sends and its [`EventSender`](sse::EventSender).
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_http::prelude::*;
/// use athenna_http::sse::Event;
///
/// async fn progress(ctx: Context) -> Result<Response> {
///     ctx.response
///         .event_stream(async |sender| {
///             sender.send(json!({ "percent": 50 })).await?;
///             sender.send(Event::new("done", json!({ "percent": 100 }))).await
///         })
///         .await
/// }
/// ```
pub mod sse {
    pub use crate::stream::{Event, EventSender, EventStream};
}
#[cfg(feature = "swagger")]
mod swagger;
#[cfg(feature = "testing")]
mod testing;
mod trust;
mod upgrade;
mod upload;
mod urls;
mod wire;

pub use athenna_http_macros::{RouteSchema, controller, interceptor, middleware, terminator};
pub use body::BodyStream;
#[cfg(feature = "artisan")]
pub use commands::RouteListCommand;
pub use config::{
    HttpConfig, HttpCookies, HttpCors, HttpHelmet, HttpLogger, HttpRateLimit, HttpRateLimitHeaders,
    HttpRequestId, HttpSession, HttpSignedUrls, HttpStaticFiles, HttpSwagger, HttpUploads,
};
pub use context::{Context, Data, ErrorContext};
pub use cookie::{Cookie, SameSite};
pub use csrf::PreventRequestForgery;
pub use exception_handler::{ExceptionHandler, HttpExceptionHandler, HttpKernel};
pub use exceptions::{
    BadGatewayException, BadRequestException, ForbiddenException, HttpException,
    InternalServerException, InvalidFilterException, MethodNotAllowedException,
    NotAcceptableException, NotFoundException, NotImplementedException, PayloadTooLargeException,
    RequestTimeoutException, ServiceUnavailableException, TooManyRequestsException,
    UnauthorizedException, UnprocessableEntityException,
};
pub use filters::{FiltersParser, OnDenied, RequestFiltersOptions};
pub use handler::Handler;
pub use helmet::{Csp, CspNonce, Helmet, HelmetValue};
pub use http::Method;
pub use middleware::{
    Interceptor, IntoInterceptor, IntoMiddleware, IntoTerminator, Middleware, Terminator,
};
pub use openapi::config::{ExternalDocs, OpenApiConfig, OpenApiTag, SecurityScheme};
pub use rate_limit::{IntoRateLimitKey, RateLimit};
pub use request::Request;
pub use response::{Response, SendFile};
pub use router::{
    MiddlewareRecord, Route, RouteGroup, RouteJson, RouteResource, RouteResourceType,
};
pub use schema::{RouteSchema, Untyped};
pub use server::{Listen, Server};
pub use session::store::{Identity, SessionStore, Write};
pub use session::{Session, StartSession};
pub use static_files::{CacheHeaders, Dotfiles};
pub use stream::{DownloadStream, JsonStream, StreamSender, Streamed};
#[cfg(feature = "testing")]
pub use testing::{PendingRequest, TestRequest, TestResponse};
#[cfg(feature = "storage")]
pub use upload::StoreFile;
pub use upload::UploadedFile;
pub use urls::ValidateSignature;

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{
        BadGatewayException, BadRequestException, BodyStream, CacheHeaders, Context, Cookie, Csp,
        CspNonce, Data, Dotfiles, DownloadStream, ErrorContext, ExternalDocs, FiltersParser,
        ForbiddenException, Helmet, HelmetValue, HttpConfig, HttpCookies, HttpCors, HttpException,
        HttpExceptionHandler, HttpHelmet, HttpKernel, HttpLogger, HttpRateLimit,
        HttpRateLimitHeaders, HttpRequestId, HttpSession, HttpSignedUrls, HttpStaticFiles,
        HttpSwagger, HttpUploads, Interceptor, InternalServerException, IntoRateLimitKey,
        InvalidFilterException, JsonStream, Listen, Method, MethodNotAllowedException, Middleware,
        MiddlewareRecord, NotAcceptableException, NotFoundException, NotImplementedException,
        OnDenied, OpenApiConfig, OpenApiTag, PayloadTooLargeException, PreventRequestForgery,
        RateLimit, Request, RequestFiltersOptions, RequestTimeoutException, Response, Route,
        RouteGroup, RouteJson, RouteResource, RouteResourceType, RouteSchema, SameSite,
        SecurityScheme, SendFile, Server, ServiceUnavailableException, Session, StartSession,
        StreamSender, Streamed, Terminator, TooManyRequestsException, UnauthorizedException,
        UnprocessableEntityException, Untyped, UploadedFile, ValidateSignature, controller,
        interceptor, middleware, terminator,
    };

    #[cfg(feature = "storage")]
    pub use crate::StoreFile;
    #[cfg(feature = "testing")]
    pub use crate::{PendingRequest, TestRequest, TestResponse};
}

/// Used by the code that the macros write. Do not use it: it changes without notice.
#[doc(hidden)]
pub mod __private {
    pub use crate::handler::{Action, ResourceController};
    pub use crate::middleware::{
        AnyInterceptor, AnyMiddleware, AnyTerminator, ByName, ByValue, REGISTRATIONS, Registered,
        Registration, Use,
    };
    pub use crate::openapi::{METHOD_DOCS, MethodDoc, type_id_of};
    #[cfg(feature = "validator")]
    pub use crate::reader::{Reader, unread, written};
    pub use crate::request::RequestParts;
    pub use crate::schema::{Answer, Part, Parts, Status, schema_of};
    /// What `athenna-websocket` uses to take a connection.
    pub mod upgrade {
        pub use crate::session::changes::{SessionChange, on_session_change};
        #[cfg(feature = "testing")]
        pub use crate::testing::open;
        pub use crate::upgrade::{
            Io, Upgraded, caught, header, host, log, matches, outside_groups, report, rooted,
            route, shown, upgrade,
        };
    }
    pub use athenna_common::{Exception, Value};
    pub use athenna_ioc as ioc;
    pub use linkme;
    pub use schemars;
}
