# Packages

One sheet per package. A sheet is a starting point: the detailed plan is written right before the package starts, because each one teaches something to the next.

The crates listed as candidates are not decided. The plan of the package compares them.

## Order of work

Each package only requires the ones above it. `core` also has optional features for `queue` and `cron`, which are added when those packages exist.

### Base

1. [common](common.md): Helpers that the other packages and the applications share: identifiers, text, files, HTTP client and secrets.
2. [config](config.md): Read environment variables and the configuration of the application.
3. [ioc](ioc.md): Create services, inject them and expose them as facades.
4. [crypt](crypt.md): Encrypt, sign and hash values with the key of the application.
5. [test](test.md): Write tests for applications: assertions, fakes and helpers.
6. [logger](logger.md): Write logs to one or more channels, in different formats.

### Support

7. [storage](storage.md): Read and write files on the local disk or on S3 with the same API.
8. [cache](cache.md): Keep values in memory or in Redis for some time.
9. [throttle](throttle.md): Respect the rate limits of the APIs that an application calls.
10. [validator](validator.md): Check and convert the data that enters the application.
11. [view](view.md): Render HTML from templates.

### Application

12. [artisan](artisan.md): Run the commands of an application.
13. [http](http.md): Receive requests: routes, controllers, middlewares, interceptors and terminators.
14. [core](core.md): Boot the application: load configs, start providers, run HTTP, workers, cron or commands, and shut down.

After `core`, the first application runs. Its memory and CPU are measured, and we decide how to continue.

### Data

15. [database](database.md): Models, relations, queries, transactions, migrations, seeders and factories.
16. [queue](queue.md): Send jobs to a queue and process them with workers.
17. [event](event.md): Emit events and run their listeners, in memory or through a queue.
18. [cron](cron.md): Run tasks at fixed times.

### The rest

19. [otel](otel.md): Send traces, metrics and logs with OpenTelemetry.
20. [mcp](mcp.md): Create MCP servers.
21. [vite](vite.md): Serve the frontend built with Vite.
22. [mail](mail.md): Send emails.
23. [resource](resource.md): Shape the data that leaves the application.
24. [sentry](sentry.md): Report errors to Sentry.
25. [cli](cli.md): The `athenna` command, installed in the computer. It creates projects and files.
26. [websocket](websocket.md): Connect to WebSockets, serve them and send messages to channels.
