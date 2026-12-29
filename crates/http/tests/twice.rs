//! Two structs with the same name are a mistake. They are in their own file, since they
//! are registered for the whole program.
#![allow(clippy::unwrap_used)]

use athenna_common::prelude::*;
use athenna_http::prelude::*;

/// The first `auth`.
#[middleware(name = "auth")]
pub struct Auth;

impl Middleware for Auth {
    async fn handle(&self, _: Context) -> Result<()> {
        Ok(())
    }
}

/// Another `auth`.
#[middleware(name = "auth")]
pub struct OtherAuth;

impl Middleware for OtherAuth {
    async fn handle(&self, _: Context) -> Result<()> {
        Ok(())
    }
}

/// An interceptor may have the name of a middleware.
#[interceptor(name = "auth")]
pub struct AuthInterceptor;

impl Interceptor for AuthInterceptor {
    async fn intercept(&self, ctx: Context) -> Result<Value> {
        Ok(ctx.response.body())
    }
}

#[test]
fn two_structs_with_one_name_are_a_mistake_of_the_routes() {
    let error = Route::register().unwrap_err();

    assert_eq!(
        json!(error.details),
        json!(["two middlewares are named `auth`"])
    );
}
