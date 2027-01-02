// athenna-allow file_too_long: a list with one entry for each page of the guide

//! The pages of the guide, so `cargo test --doc` compiles their examples as a project
//! would write them, with `use athenna::prelude::*`.
//!
//! Only `cargo test --doc` reads this module: the pages are outside of this crate, and a
//! published crate never compiles it.

/// Writes one item whose description is the page, when its packages are enabled.
macro_rules! page {
    ($cfg:meta, $name:ident, $path:literal) => {
        #[cfg($cfg)]
        #[doc = include_str!($path)]
        pub struct $name;
    };
}

// Getting Started
page!(
    all(feature = "core", feature = "http", feature = "test"),
    Installation,
    "../../core/guide/installation.md"
);
page!(
    feature = "core",
    DirectoryStructure,
    "../../core/guide/structure.md"
);
page!(
    feature = "config",
    Configuration,
    "../../config/guide/configuration.md"
);

page!(
    all(feature = "core", feature = "http"),
    Deployment,
    "../../core/guide/deployment.md"
);

// AI Agents
page!(
    feature = "common",
    CodingWithAgents,
    "../../cli/guide/agents.md"
);
page!(feature = "common", ProjectMap, "../../cli/guide/map.md");
page!(feature = "common", CodeQuality, "../../cli/guide/lint.md");
page!(feature = "common", CodeReview, "../../cli/guide/review.md");

// Architecture Concepts
page!(
    all(
        feature = "core",
        feature = "http",
        feature = "logger",
        feature = "artisan"
    ),
    ApplicationLifecycle,
    "../../core/guide/lifecycle.md"
);
page!(
    all(feature = "ioc", feature = "config", feature = "test"),
    ServiceContainer,
    "../../ioc/guide/container.md"
);
page!(
    all(feature = "ioc", feature = "config"),
    ServiceProviders,
    "../../ioc/guide/providers.md"
);
page!(
    all(feature = "ioc", feature = "test"),
    Facades,
    "../../ioc/guide/facades.md"
);

// The Basics
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common"
    ),
    Routing,
    "../../http/guide/routing.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common",
        feature = "ioc",
        feature = "logger"
    ),
    Middleware,
    "../../http/guide/middleware.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common"
    ),
    CsrfProtection,
    "../../http/guide/csrf.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common",
        feature = "ioc"
    ),
    Controllers,
    "../../http/guide/controllers.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common",
        feature = "validator",
        feature = "storage"
    ),
    HttpRequests,
    "../../http/guide/requests.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common",
        feature = "view",
        feature = "storage"
    ),
    HttpResponses,
    "../../http/guide/responses.md"
);
page!(
    all(feature = "view", feature = "config", feature = "common"),
    Views,
    "../../view/guide/views.md"
);
page!(
    all(feature = "view", feature = "common"),
    EdgeTemplates,
    "../../view/guide/templates.md"
);
page!(
    all(
        feature = "vite",
        feature = "view",
        feature = "http",
        feature = "config",
        feature = "common"
    ),
    AssetBundling,
    "../../vite/guide/vite.md"
);
page!(
    all(
        feature = "http",
        feature = "cache",
        feature = "config",
        feature = "common"
    ),
    UrlGeneration,
    "../../http/guide/urls.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common",
        feature = "cache"
    ),
    HttpSession,
    "../../http/guide/session.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common"
    ),
    Cookies,
    "../../http/guide/cookies.md"
);
page!(
    feature = "common",
    ErrorHandling,
    "../../common/guide/errors.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common"
    ),
    HttpErrors,
    "../../http/guide/errors.md"
);

page!(
    all(feature = "logger", feature = "common", feature = "config"),
    Logging,
    "../../logger/guide/logging.md"
);
page!(
    all(
        feature = "validator",
        feature = "crypt",
        feature = "config",
        feature = "common"
    ),
    Validation,
    "../../validator/guide/validation.md"
);

// Digging Deeper
page!(
    all(feature = "artisan", feature = "common", feature = "core"),
    ArtisanConsole,
    "../../artisan/guide/console.md"
);
page!(
    all(
        feature = "cache",
        feature = "redis",
        feature = "config",
        feature = "common"
    ),
    Cache,
    "../../cache/guide/cache.md"
);
page!(
    feature = "common",
    Concurrency,
    "../../common/guide/concurrency.md"
);
page!(
    all(feature = "storage", feature = "config", feature = "common"),
    FileStorage,
    "../../storage/guide/storage.md"
);
page!(
    all(feature = "http-client", feature = "test"),
    HttpClient,
    "../../common/guide/http-client.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common"
    ),
    HttpServer,
    "../../http/guide/server.md"
);
page!(
    all(
        feature = "http",
        feature = "swagger",
        feature = "test",
        feature = "config",
        feature = "common"
    ),
    OpenApiAndSwagger,
    "../../http/guide/openapi.md"
);
page!(
    feature = "common",
    Processes,
    "../../common/guide/processes.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "cache",
        feature = "config",
        feature = "common",
        feature = "logger"
    ),
    RateLimiting,
    "../../http/guide/rate-limiting.md"
);
page!(
    all(
        feature = "throttle",
        feature = "cache",
        feature = "config",
        feature = "common"
    ),
    Throttle,
    "../../throttle/guide/throttle.md"
);
page!(
    all(feature = "websocket", feature = "test", feature = "common"),
    WebSocketClient,
    "../../websocket/guide/websocket.md"
);
page!(
    all(feature = "full", feature = "test"),
    WebSocketServer,
    "../../websocket/guide/server.md"
);
page!(
    all(feature = "full", feature = "test"),
    WebSocketChannels,
    "../../websocket/guide/channels.md"
);

// Security
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common",
        feature = "view"
    ),
    CorsAndSecurityHeaders,
    "../../http/guide/security-headers.md"
);
page!(
    all(feature = "crypt", feature = "config"),
    Encryption,
    "../../crypt/guide/encryption.md"
);
page!(
    all(feature = "crypt", feature = "config"),
    Hashing,
    "../../crypt/guide/hashing.md"
);

// Database
page!(
    all(
        feature = "postgres",
        feature = "test",
        feature = "artisan",
        feature = "logger",
        feature = "config",
        feature = "common"
    ),
    DatabaseGettingStarted,
    "../../database/guide/database.md"
);
page!(
    all(
        feature = "postgres",
        feature = "test",
        feature = "artisan",
        feature = "logger",
        feature = "config",
        feature = "common"
    ),
    DatabaseQueryBuilder,
    "../../database/guide/queries.md"
);
page!(
    all(
        feature = "postgres",
        feature = "test",
        feature = "artisan",
        feature = "logger",
        feature = "config",
        feature = "common"
    ),
    DatabasePagination,
    "../../database/guide/pagination.md"
);

// Testing
page!(
    all(
        feature = "test",
        feature = "ioc",
        feature = "http-client",
        feature = "postgres",
        feature = "artisan"
    ),
    Testing,
    "../../test/guide/testing.md"
);
page!(
    all(
        feature = "http",
        feature = "test",
        feature = "config",
        feature = "common",
        feature = "http-client",
        feature = "core"
    ),
    HttpTests,
    "../../http/guide/http-tests.md"
);
page!(
    all(feature = "test", feature = "artisan"),
    ConsoleTests,
    "../../artisan/guide/console-tests.md"
);

// Utilities
page!(feature = "common", Checks, "../../common/guide/checks.md");
page!(feature = "common", Colors, "../../common/guide/colors.md");
page!(
    feature = "common",
    DatesAndTime,
    "../../common/guide/dates.md"
);
page!(feature = "common", Enums, "../../common/guide/enums.md");
page!(feature = "common", Json, "../../common/guide/json.md");
page!(feature = "common", Lists, "../../common/guide/lists.md");
page!(feature = "common", Numbers, "../../common/guide/numbers.md");
page!(
    feature = "common",
    Pagination,
    "../../common/guide/pagination.md"
);
page!(
    feature = "common",
    PathsAndFiles,
    "../../common/guide/files.md"
);
page!(feature = "common", Secrets, "../../common/guide/secrets.md");
page!(feature = "common", Strings, "../../common/guide/strings.md");
