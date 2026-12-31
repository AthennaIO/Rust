// Measures the same two routes in each application, one at a time, and writes `results.json`,
// which the website shows. Run `./setup.sh` before, on a computer that is doing nothing else.
import { execFileSync, spawn } from "node:child_process";
import { createRequire } from "node:module";
import { readFileSync, writeFileSync } from "node:fs";
import os from "node:os";

const here = (path) => new URL(path, import.meta.url).pathname;
const autocannon = createRequire(here("./node/"))("autocannon");
const sleep = (ms) => new Promise((go) => setTimeout(go, ms));
const middle = (list) =>
  list.toSorted((a, b) => a - b)[Math.floor(list.length / 2)];
const version = (name) =>
  JSON.parse(readFileSync(here(`./node/node_modules/${name}/package.json`)))
    .version;
const adonis = here("./build/adonis/");

const PORT = 4870;
const ROUNDS = 3;
const SECONDS = 6;
const CONNECTIONS = 64;

const APPS = [
  {
    name: "Athenna",
    version: "0.1.0",
    command: [here("../target/release/bench"), "serve"],
    cwd: here("./athenna"),
    env: {
      TOKIO_WORKER_THREADS: "1",
      LOG_HTTP: "false",
      APP_ENV: "production",
      APP_KEY: "x".repeat(32),
      APP_URL: "http://127.0.0.1",
    },
  },
  {
    name: "Fastify",
    version: version("fastify"),
    command: ["node", here("./node/fastify.js")],
  },
  {
    name: "AdonisJS",
    version: JSON.parse(
      readFileSync(`${adonis}node_modules/@adonisjs/core/package.json`),
    ).version,
    command: ["node", "bin/server.js"],
    cwd: `${adonis}build`,
  },
  {
    name: "Express",
    version: version("express"),
    command: ["node", here("./node/express.js")],
  },
];

const ROUTES = {
  read: { path: "/orders/7", method: "GET" },
  write: {
    path: "/orders/7/items",
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({
      name: "Notebook",
      email: "ana@example.com",
      quantity: 2,
    }),
  },
};

const url = (path) => `http://127.0.0.1:${PORT}${path}`;

/** The memory in MB, and the time of processor in seconds, of a program. */
function usage(pid) {
  const [rss, time] = execFileSync("ps", ["-o", "rss=,time=", "-p", pid])
    .toString()
    .trim()
    .split(/\s+/);

  return {
    memory: Number(rss) / 1024,
    cpu: time.split(":").reduce((total, part) => total * 60 + Number(part), 0),
  };
}

async function start(app) {
  const from = performance.now();
  const [program, ...args] = app.command;
  const child = spawn(program, args, {
    cwd: app.cwd,
    env: {
      ...process.env,
      NODE_ENV: "production",
      HOST: "127.0.0.1",
      PORT,
      ...app.env,
    },
    stdio: "ignore",
  });

  for (;;) {
    try {
      const response = await fetch(url("/orders/7"));

      if (response.status !== 200)
        throw new Error(`${app.name} answered ${response.status}`);

      return { child, ready: performance.now() - from };
    } catch (error) {
      if (
        child.exitCode !== null ||
        !/fetch failed/.test(error.message) ||
        performance.now() - from > 15000
      ) {
        child.kill("SIGKILL");
        throw error;
      }

      await sleep(1);
    }
  }
}

const stop = (child) =>
  new Promise((done) => {
    child.once("exit", done);
    child.kill("SIGTERM");
    setTimeout(() => child.kill("SIGKILL"), 3000).unref();
  });

const load = (route, duration) =>
  autocannon({
    ...route,
    url: url(route.path),
    connections: CONNECTIONS,
    workers: 3,
    duration,
  });

/** Every application must give the same answers, or the numbers mean nothing. */
async function agree(app) {
  const read = await (await fetch(url("/orders/7"))).json();
  const made = await fetch(url(ROUTES.write.path), ROUTES.write);
  const item = await made.json();
  const bad = await fetch(url(ROUTES.write.path), {
    ...ROUTES.write,
    body: JSON.stringify({ name: "N", email: "no", quantity: 0 }),
  });

  if (
    read.total !== 4990 ||
    read.id !== 7 ||
    made.status !== 201 ||
    item.order !== 7 ||
    item.quantity !== 2 ||
    ![400, 422].includes(bad.status)
  ) {
    throw new Error(
      `${app.name} answers something else: ${JSON.stringify([read, item, bad.status])}`,
    );
  }
}

const found = new Map(
  APPS.map((app) => [
    app.name,
    { ready: [], idle: [], busy: [], read: [], write: [] },
  ]),
);

// Each round goes through all of them, so a slow moment of the computer is not of one only.
for (let round = 0; round < ROUNDS; round++) {
  for (const app of APPS) {
    const mine = found.get(app.name);

    // The first start reads the program from the disk, so it does not count.
    for (let i = 0; i < 4; i++) {
      const { child, ready } = await start(app);

      if (i) mine.ready.push(ready);

      await stop(child);
    }

    const { child } = await start(app);

    await agree(app);
    await sleep(500);
    mine.idle.push(usage(child.pid).memory);
    await load(ROUTES.read, 2);
    await load(ROUTES.write, 1);

    for (const [name, route] of Object.entries(ROUTES)) {
      const before = usage(child.pid).cpu;
      const result = await load(route, SECONDS);

      if (result.non2xx || result.errors)
        throw new Error(`${app.name} failed under load`);

      mine[name].push({
        rate: result.requests.average,
        p99: result.latency.p99,
        cores: (usage(child.pid).cpu - before) / SECONDS,
      });
      mine.busy.push(usage(child.pid).memory);
    }

    await stop(child);
    console.log(round + 1, app.name, mine.read.at(-1), mine.write.at(-1));
  }
}

/** How long a program takes to answer after a change of the code, as an agent waits for it. */
function wait(...args) {
  const file = here("./athenna/src/lib.rs");
  const code = readFileSync(file, "utf8");
  const cargo = () =>
    execFileSync("cargo", args, { cwd: here("./athenna"), stdio: "pipe" });
  const times = [];

  cargo();

  try {
    for (let i = 1; i <= 5; i++) {
      writeFileSync(
        file,
        code.replace('"total": 4990', `"total": 4990, "try": ${i}`),
      );

      const from = performance.now();

      cargo();
      times.push(performance.now() - from);
    }
  } finally {
    writeFileSync(file, code);
  }

  return Number((middle(times) / 1000).toFixed(2));
}

const agent = {
  check: wait("check", "--quiet"),
  test: wait("test", "--quiet", "--test", "orders"),
};

const route = (runs) => ({
  rate: Math.round(middle(runs.map((run) => run.rate))),
  p99: middle(runs.map((run) => run.p99)),
  cores: Number(middle(runs.map((run) => run.cores)).toFixed(2)),
});

writeFileSync(
  here("./results.json"),
  `${JSON.stringify(
    {
      date: new Date().toISOString().slice(0, 10),
      machine: `${os.cpus()[0].model}, ${os.cpus().length} cores, ${os.platform() === "darwin" ? "macOS" : os.platform()}`,
      node: process.version,
      connections: CONNECTIONS,
      rounds: ROUNDS,
      seconds: SECONDS,
      agent,
      apps: APPS.map(({ name, version }) => {
        const mine = found.get(name);

        return {
          name,
          version,
          ready: Math.round(middle(mine.ready)),
          idle: Math.round(middle(mine.idle)),
          busy: Math.round(Math.max(...mine.busy)),
          read: route(mine.read),
          write: route(mine.write),
        };
      }),
    },
    null,
    2,
  )}\n`,
);
