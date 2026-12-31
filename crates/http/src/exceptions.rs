//! The errors of HTTP, each one with its status and its code.
//!
//! They are written for the client: outside debug mode, an error of 500 or more created
//! with one of them shows its message, where any other error of 500 or more shows only a
//! generic one.

use athenna_common::Exception;

macro_rules! exceptions {
    ($(
        $(#[$doc:meta])*
        $name:ident, $status:literal, $code:literal, $example:literal;
    )*) => {
        /// The names of these errors. They are written for the client, so their message is
        /// shown even with a status of 500 or more.
        pub(crate) const FOR_THE_CLIENT: &[&str] = &[$(stringify!($name)),*];

        $(
        $(#[$doc])*
        #[derive(Debug, Clone, Copy)]
        pub struct $name;

        impl $name {
            #[doc = concat!(
                "Create the error, with status ", stringify!($status), " and the code `", $code,
                "`. Chain the methods of [`Exception`](struct@athenna_common::Exception), as `.help()`, to add more.\n\n",
                "# Examples\n\n",
                "```\n",
                "use athenna_common::prelude::*;\n",
                "use athenna_http::prelude::*;\n\n",
                "async fn handle(ctx: Context) -> Result<Response> {\n",
                "    return Err(", stringify!($name), "::new(\"", $example, "\"));\n",
                "}\n\n",
                "let error = ", stringify!($name), "::new(\"", $example, "\");\n\n",
                "assert_eq!(error.status, ", stringify!($status), ");\n",
                "assert_eq!(error.code, \"", $code, "\");\n",
                "assert_eq!(error.name, \"", stringify!($name), "\");\n",
                "```",
            )]
            #[allow(
                clippy::new_ret_no_self,
                reason = "an error of HTTP is an `Exception`, so `?` and the handler need nothing else"
            )]
            #[track_caller]
            pub fn new(message: impl Into<String>) -> Exception {
                let mut exception = Exception::new(message).status($status).code($code);

                exception.name = stringify!($name).to_string();
                exception
            }
        }
        )*
    };
}

exceptions! {
    /// An error of HTTP with any status: 500 unless `.status()` changes it.
    HttpException, 500, "E_HTTP_ERROR", "The partner API did not answer";
    /// 400: the request is wrong, as a body that is not JSON.
    BadRequestException, 400, "E_BAD_REQUEST_ERROR", "The body is not valid";
    /// 401: who made the request is not known, as without a token.
    UnauthorizedException, 401, "E_UNAUTHORIZED_ERROR", "The token has expired";
    /// 403: who made the request is known, but may not do it.
    ForbiddenException, 403, "E_FORBIDDEN_ERROR", "Only an admin may do it";
    /// 404: what the request asks for does not exist.
    NotFoundException, 404, "E_NOT_FOUND_ERROR", "The order was not found";
    /// 405: the resource does not accept this method.
    MethodNotAllowedException, 405, "E_METHOD_NOT_ALLOWED_ERROR", "The order is read only";
    /// 406: no answer has a format that the request accepts.
    NotAcceptableException, 406, "E_NOT_ACCEPTABLE_ERROR", "Only JSON is available";
    /// 408: the request took too long.
    RequestTimeoutException, 408, "E_REQUEST_TIMEOUT_ERROR", "The report took too long";
    /// 413: the body is too big.
    PayloadTooLargeException, 413, "E_PAYLOAD_TOO_LARGE_ERROR", "The file is too big";
    /// 422: the request is understood, but its data is wrong.
    UnprocessableEntityException, 422, "E_UNPROCESSABLE_ENTITY_ERROR", "The date is in the past";
    /// 429: the client made too many requests, as past a rate limit.
    TooManyRequestsException, 429, "E_TOO_MANY_REQUESTS_ERROR", "Rate limit exceeded, retry in 1 minute";
    /// 500: something failed in the application.
    InternalServerException, 500, "E_INTERNAL_ERROR", "The report could not be created";
    /// 501: the server does not do it yet.
    NotImplementedException, 501, "E_NOT_IMPLEMENTED_ERROR", "Refunds are not available yet";
    /// 502: another server, that this one called, answered wrong.
    BadGatewayException, 502, "E_BAD_GATEWAY_ERROR", "The partner API failed";
    /// 503: the server cannot answer now, as in a maintenance.
    ServiceUnavailableException, 503, "E_SERVICE_UNAVAILABLE_ERROR", "Try again in a minute";
}

/// 422: the client sent a filter that `ctx.request.filters()` does not allow, as a column
/// in `select` that is not in its list.
#[derive(Debug, Clone, Copy)]
pub struct InvalidFilterException;

impl InvalidFilterException {
    /// Create the error, with status 422 and the code `E_INVALID_FILTER`, for the value of a
    /// parameter of the query. `.help()` replaces its help.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_http::prelude::*;
    ///
    /// let error = InvalidFilterException::new("where", "password");
    ///
    /// assert_eq!(error.status, 422);
    /// assert_eq!(error.code, "E_INVALID_FILTER");
    /// assert_eq!(error.message, "The value \"password\" is not allowed in the \"where\" query parameter.");
    /// ```
    #[allow(
        clippy::new_ret_no_self,
        reason = "an error of HTTP is an `Exception`, so `?` and the handler need nothing else"
    )]
    #[track_caller]
    pub fn new(parameter: &str, value: &str) -> Exception {
        let mut exception = Exception::new(format!(
            "The value \"{value}\" is not allowed in the \"{parameter}\" query parameter."
        ))
        .status(422)
        .code("E_INVALID_FILTER")
        .help(format!(
            "Remove \"{value}\" from the \"{parameter}\" query parameter or ask for it to be allowed in this route."
        ));

        exception.name = "InvalidFilterException".to_string();
        exception
    }
}
