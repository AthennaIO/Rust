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
mod config;
mod context;
mod dispatch;
mod exception_handler;
mod exceptions;
mod filters;
mod handler;
mod middleware;
mod openapi;
mod request;
mod response;
mod router;
mod schema;
mod server;
#[cfg(feature = "swagger")]
mod swagger;
#[cfg(feature = "testing")]
mod testing;

pub use athenna_http_macros::{RouteSchema, controller, interceptor, middleware, terminator};
pub use config::{HttpConfig, HttpLogger, HttpSwagger};
pub use context::{Context, Data, ErrorContext};
pub use exception_handler::{ExceptionHandler, HttpExceptionHandler, HttpKernel};
pub use exceptions::{
    BadGatewayException, BadRequestException, ForbiddenException, HttpException,
    InternalServerException, InvalidFilterException, MethodNotAllowedException,
    NotAcceptableException, NotFoundException, NotImplementedException, PayloadTooLargeException,
    RequestTimeoutException, ServiceUnavailableException, UnauthorizedException,
    UnprocessableEntityException,
};
pub use filters::{FiltersParser, OnDenied, RequestFiltersOptions};
pub use handler::Handler;
pub use http::Method;
pub use middleware::{
    Interceptor, IntoInterceptor, IntoMiddleware, IntoTerminator, Middleware, Terminator,
};
pub use openapi::config::{ExternalDocs, OpenApiConfig, OpenApiTag, SecurityScheme};
pub use request::Request;
pub use response::{Response, SendFile};
pub use router::{Route, RouteGroup, RouteJson, RouteResource, RouteResourceType};
pub use schema::{RouteSchema, Untyped};
pub use server::{Listen, Server};
#[cfg(feature = "testing")]
pub use testing::{PendingRequest, TestRequest, TestResponse};

/// Everything a project needs to use this crate, in one import.
pub mod prelude {
    pub use crate::{
        BadGatewayException, BadRequestException, Context, Data, ErrorContext, ExternalDocs,
        FiltersParser, ForbiddenException, HttpConfig, HttpException, HttpExceptionHandler,
        HttpKernel, HttpLogger, HttpSwagger, Interceptor, InternalServerException,
        InvalidFilterException, Listen, Method, MethodNotAllowedException, Middleware,
        NotAcceptableException, NotFoundException, NotImplementedException, OnDenied,
        OpenApiConfig, OpenApiTag, PayloadTooLargeException, Request, RequestFiltersOptions,
        RequestTimeoutException, Response, Route, RouteGroup, RouteJson, RouteResource,
        RouteResourceType, RouteSchema, SecurityScheme, SendFile, Server,
        ServiceUnavailableException, Terminator, UnauthorizedException,
        UnprocessableEntityException, Untyped, controller, interceptor, middleware, terminator,
    };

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
    pub use crate::request::RequestParts;
    pub use crate::schema::{Answer, Part, Parts, Reader, Status, schema_of, unread};
    pub use athenna_common::{Exception, Value};
    pub use athenna_ioc as ioc;
    pub use linkme;
    pub use schemars;
}

// The packages that this one will use. Cargo already checks their order, and each line
// goes away when its package is used for real.
#[cfg(feature = "artisan")]
use athenna_artisan as _;
