use athenna_common::{Error, Exception};

/// What can go wrong with the files of Vite or with a render of React.
///
/// # Examples
///
/// ```
/// use athenna_vite::ViteError;
///
/// let error = ViteError::NotInManifest { path: "resources/app/app.tsx".into() };
///
/// assert!(error.to_string().starts_with("`resources/app/app.tsx` is not in the manifest of Vite"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error, Exception)]
#[non_exhaustive]
pub enum ViteError {
    /// There is no build, and the Vite server is not running.
    // A template keeps only the message of an error, so what to run is in it, not in `help`.
    #[error(
        "the manifest of Vite cannot be read in `{path}`: {reason}. Run `npx vite` while you develop, or `npx vite build`"
    )]
    #[exception(
        code = "E_VITE_MANIFEST",
        help = "Build the frontend before the application starts. In a test without the frontend, set `vite.enabled` to `false`."
    )]
    Manifest {
        /// The path of the manifest.
        path: String,
        /// Why it cannot be read.
        reason: String,
    },

    /// The build does not have the file.
    #[error(
        "`{path}` is not in the manifest of Vite. Add it to `entrypoints` of the athenna plugin, or import it in the frontend, and run `npx vite build`"
    )]
    #[exception(
        code = "E_VITE_NOT_IN_MANIFEST",
        help = "The `entrypoints` are in your Vite configuration. The path starts at the folder of the project, as `resources/app/app.tsx`."
    )]
    NotInManifest {
        /// The path of the file, as `resources/app/app.tsx`.
        path: String,
    },

    /// `public/hot` exists, and the Vite server of its URL does not answer.
    #[error("the Vite server does not answer in `{url}`: {reason}")]
    #[exception(
        code = "E_VITE_SERVER",
        help = "Run `npx vite`. If it stopped without cleaning, delete the file `public/hot` to use the build."
    )]
    Server {
        /// The URL of the Vite server.
        url: String,
        /// Why it does not answer.
        reason: String,
    },

    /// The program that renders React cannot start.
    #[error("the program that renders React cannot start: {reason}")]
    #[exception(
        code = "E_VITE_SSR_START",
        help = "Run `npx vite build --ssr`, with `ssrEntrypoints` in the athenna plugin, and install Node.js 20 or newer in the server. `vite.ssr` has the paths of both."
    )]
    Start {
        /// Why it cannot start.
        reason: String,
    },

    /// The arguments of a component cannot be sent to React.
    #[error("the arguments of `{method}` {reason}")]
    #[exception(
        code = "E_VITE_SSR_ARGUMENTS",
        help = "Pass a tuple, as `(url, user)`, a list, as `json!([url])`, or `()` for none."
    )]
    Arguments {
        /// The function of the entrypoint.
        method: String,
        /// What is wrong, without the values.
        reason: String,
    },

    /// The component failed. The message has the stack of JavaScript.
    #[error("React could not render `{method}`: {message}")]
    #[exception(
        code = "E_VITE_SSR_RENDER",
        help = "Fix the component, or render the page without it: `hydrateRoot()` needs the HTML, so use `createRoot()` in that case."
    )]
    Render {
        /// The function of the entrypoint.
        method: String,
        /// The error of JavaScript, with its stack.
        message: String,
    },

    /// The component took longer than `vite.ssr.timeout`.
    #[error("React took too long to render `{method}`")]
    #[exception(
        code = "E_VITE_SSR_TIMEOUT",
        help = "Pass the data to the component instead of fetching it there, or change `vite.ssr.timeout`."
    )]
    Timeout {
        /// The function of the entrypoint.
        method: String,
    },

    /// The program that renders React stopped in the middle of a render. The next render
    /// starts it again.
    #[error("the program that renders React stopped")]
    #[exception(
        code = "E_VITE_SSR_STOPPED",
        help = "Read what it wrote in the error output of the application."
    )]
    Stopped,
}
