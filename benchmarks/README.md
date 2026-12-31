# Benchmarks

The numbers on the website come from here. `run.mjs` writes `results.json`, and the website reads
that file, so nobody types a number by hand.

```bash
./setup.sh     # Builds each application as it runs in production
node run.mjs   # Measures, for about 5 minutes, and writes results.json
```

Close what uses the processor before you run it.

## What it measures

The same two routes, written in the usual way of each framework:

- `GET /orders/:id` answers an order as JSON.
- `POST /orders/:id/items` validates a body of JSON and answers `201`, or an error for a wrong body.

For each application, one at a time:

- **Start**: from the command to the first answer.
- **Memory at rest** and **under load**: the resident memory of the process.
- **Requests a second**: 64 connections for 6 seconds on each route.

Each round goes through all the applications, and the result is the median of 3 rounds. The script
stops if an application gives a different answer or fails under load.

For the agent, it changes a route five times and takes the median of how long `cargo check` and
`cargo test` take, with the dependencies already built. The first build takes much longer, and it
is not in these numbers.

## What is on and off

- Every application uses one core: one process of Node.js, or one worker thread of Athenna.
- The log of each request is off in all of them.
- The rate limit of Athenna is off, because the others have none.
- The security headers of Athenna are on, as they are by default. Express and Fastify send none.
- AdonisJS is its official starter kit for an API, without sessions, CSRF and authentication.

## What it does not tell

The load comes from the same computer, and the routes use no database, so these are not the
numbers of a real application. Compare the applications with each other, on your own computer.
