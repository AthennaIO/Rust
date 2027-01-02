# Benchmarks

The numbers on the website come from here. `run.mjs` writes `results.json`, and the website reads
that file, so nobody types a number by hand.

```bash
./build.sh     # Builds an image of each framework, as it runs in production
node run.mjs   # Measures, for about two hours, and writes results.json
```

It needs Docker with 4 cores and 4 GB of memory, on Linux or in a Linux machine. Close what uses
the processor before you run it. To build the images it needs 8 GB, or 4 GB and a swap, because the
LTO of Laravel Rust takes much memory.

## What it measures

The same two routes, written in the usual way of each framework and with its own validation:

- `GET /orders/:id` answers an order as JSON.
- `POST /orders/:id/items` validates a body of JSON and answers `201`, or an error for a wrong body.

For each framework, one at a time, in a container with one core and 1 GB:

- **Start**: from the command to the first answer. The program that measures runs inside the
  container, so the time of Docker is not in the number.
- **Memory at rest** and **under load**: all the processes of the container, without the cache of
  files, as `docker stats` shows it.
- **Requests a second**: 60 connections for 8 seconds on each route, after 90 seconds to warm up.
  Java and .NET need that time, because they compile the busy code while it runs: here Spring Boot
  takes 80 seconds to reach its speed, and ASP.NET Core 30. `wrk` gives the
  load from the other three cores.

Each round goes through all the frameworks, and the result is the median of 3 rounds. The script
stops if one gives a different answer, takes a wrong body or fails under load.

For the agent, it changes a route of Athenna five times and takes the median of how long
`cargo check` and `cargo test` take, outside of the container and with the dependencies already
built. This is the build of development, without LTO, because it is the one that you wait for all
day. The first build takes much longer, and it is not in these numbers.

## How each one runs

| Framework | In production |
| --- | --- |
| Athenna | Its defaults, without the limit of requests, built with LTO and a profile (PGO), as its guide says |
| Laravel Rust | Routes of its `api` group, with the allocator of its new projects, built with LTO and a profile |
| Gin | Release mode, with `Recovery`, built with a profile |
| ASP.NET Core | Minimal APIs with `AddValidation()`, on Kestrel |
| Spring Boot | Spring MVC on Tomcat, extracted and with the AOT cache |
| Fastify | Its schemas, which also write the JSON |
| AdonisJS | The starter kit for an API, with VineJS |
| Laravel PHP | nginx and PHP-FPM, with OPcache and `artisan optimize` |
| Django | Gunicorn with 3 workers of 2 threads, and a form that validates |
| Rails | An application of `--api` on Puma, with bootsnap |
| Axum | The crate `validator`, built with LTO and a profile |

- Athenna runs as a new project runs in production: the security headers, the id of each request
  and its span, the validation with the error of each field, the limits of time and of size, and
  the panics that become an answer 500 are all on. Two defaults are off: its limit of requests,
  because it would refuse the load, and its log of each request, as in all of them.
- ASP.NET Core opens an activity and a log scope for each request too, which is its span.
- A profile shows the compiler which code is busy, from a short run of the same two routes. .NET
  and Java do this by themselves while they run, so what compiles before, in Rust and in Go, has it
  too.
- The log of each request is off in all of them.
- Sessions, CSRF, authentication and database are off in all of them.
- The security headers of Athenna are on, as they are by default: three in a JSON. Most of the
  others send none or a few.
- Axum is a library of routes and not a complete framework, so it is not on the website. It answers
  more requests than Athenna and does less in each one, so it shows what the rest of Athenna
  costs. Its numbers are in `results.json`, with the others.

## What it does not tell

The routes use no database, so these are not the numbers of a real application. Compare the
frameworks with each other, on your own computer.
