use std::future::Future;
use std::pin::Pin;

use athenna_common::Result;
use linkme::distributed_slice;

/// A kind of application that Athenna runs. A provider chooses the ones it runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Application {
    /// The HTTP server.
    Http,
    /// A command of `artisan`.
    Console,
    /// The scheduler of cron jobs.
    Cron,
    /// A worker of the queues.
    Worker,
}

impl Application {
    /// Every kind of application.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::Application;
    ///
    /// assert!(Application::all().contains(&Application::Cron));
    /// ```
    pub fn all() -> Vec<Self> {
        vec![Self::Http, Self::Console, Self::Cron, Self::Worker]
    }
}

/// What a service provider does when the application starts and stops.
///
/// Put `#[provider]` on the struct, and write only the methods it needs. The boot runs
/// `register()` of every provider, then `boot()` of every one, and `shutdown()` when the
/// application stops.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
/// use athenna_ioc::prelude::*;
///
/// #[provider]
/// struct AppProvider;
///
/// impl Provider for AppProvider {
///     async fn boot(&self) -> Result<()> {
///         Ok(())
///     }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a provider",
    note = "implement `Provider` for it: `impl Provider for {Self} {{}}`"
)]
pub trait Provider: Send + Sync + 'static {
    /// Create or replace services, with [`Ioc::instance()`](crate::Ioc::instance). It
    /// runs before any `boot()`.
    ///
    /// # Errors
    ///
    /// The error of the provider stops the application.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_ioc::prelude::*;
    ///
    /// #[service]
    /// struct Prices {
    ///     #[value("app.prices.fee", default = 5)]
    ///     fee: u32,
    /// }
    ///
    /// #[provider]
    /// struct PricesProvider;
    ///
    /// impl Provider for PricesProvider {
    ///     async fn register(&self) -> Result<()> {
    ///         Ioc::instance(Prices { fee: 9 });
    ///
    ///         Ok(())
    ///     }
    /// }
    /// ```
    fn register(&self) -> impl Future<Output = Result<()>> + Send {
        async { Ok(()) }
    }

    /// Prepare what needs `.await`, such as a connection. Every service already exists.
    ///
    /// # Errors
    ///
    /// The error of the provider stops the application.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_ioc::prelude::*;
    ///
    /// #[provider]
    /// struct CacheProvider;
    ///
    /// impl Provider for CacheProvider {
    ///     async fn boot(&self) -> Result<()> {
    ///         sleep(1.milliseconds()).await;
    ///
    ///         Ok(())
    ///     }
    /// }
    /// ```
    fn boot(&self) -> impl Future<Output = Result<()>> + Send {
        async { Ok(()) }
    }

    /// Close what the provider opened. It runs when the application stops.
    ///
    /// # Errors
    ///
    /// The error of the provider is reported, and the others still run.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    /// use athenna_ioc::prelude::*;
    ///
    /// #[provider]
    /// struct QueueProvider;
    ///
    /// impl Provider for QueueProvider {
    ///     async fn shutdown(&self) -> Result<()> {
    ///         Ok(())
    ///     }
    /// }
    /// ```
    fn shutdown(&self) -> impl Future<Output = Result<()>> + Send {
        async { Ok(()) }
    }

    /// The applications that run this provider. All of them, unless it says otherwise.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_ioc::prelude::*;
    ///
    /// #[provider]
    /// struct RoutesProvider;
    ///
    /// impl Provider for RoutesProvider {
    ///     fn applications(&self) -> Vec<Application> {
    ///         vec![Application::Http, Application::Console]
    ///     }
    /// }
    ///
    /// assert_eq!(RoutesProvider.applications().len(), 2);
    /// ```
    fn applications(&self) -> Vec<Application> {
        Application::all()
    }
}

type Running<'a> = Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;

/// A provider, as the boot runs it.
#[doc(hidden)]
pub trait RunProvider: Send + Sync {
    /// `Provider::register()`.
    fn register(&self) -> Running<'_>;
    /// `Provider::boot()`.
    fn boot(&self) -> Running<'_>;
    /// `Provider::shutdown()`.
    fn shutdown(&self) -> Running<'_>;
    /// `Provider::applications()`.
    fn applications(&self) -> Vec<Application>;
}

impl<P: Provider> RunProvider for P {
    fn register(&self) -> Running<'_> {
        Box::pin(Provider::register(self))
    }

    fn boot(&self) -> Running<'_> {
        Box::pin(Provider::boot(self))
    }

    fn shutdown(&self) -> Running<'_> {
        Box::pin(Provider::shutdown(self))
    }

    fn applications(&self) -> Vec<Application> {
        Provider::applications(self)
    }
}

/// A provider created by its registration.
#[doc(hidden)]
pub type BoxedProvider = Box<dyn RunProvider>;

/// A struct with `#[provider]`.
#[doc(hidden)]
pub struct ProviderRegistration {
    /// The path of the struct, such as `app::providers::AppProvider`.
    pub name: &'static str,
    /// Create the provider.
    pub create: fn() -> BoxedProvider,
}

/// Every provider, from every crate that is linked.
#[doc(hidden)]
#[distributed_slice]
pub static PROVIDERS: [ProviderRegistration];

/// The providers of an application, with their names, sorted by name. The boot of `core`
/// runs them and decides their order.
#[doc(hidden)]
pub fn providers(application: Application) -> Vec<(&'static str, BoxedProvider)> {
    let mut found: Vec<_> = PROVIDERS
        .iter()
        .map(|registration| (registration.name, (registration.create)()))
        .filter(|(_, provider)| provider.applications().contains(&application))
        .collect();

    found.sort_by_key(|(name, _)| *name);
    found
}
