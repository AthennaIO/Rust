// Measures the same two routes in each framework, one at a time, and writes `results.json`,
// which the website shows. Run `./build.sh` before. `DOCKER` is the command of Docker.
import { execFile, execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import { promisify } from 'node:util'

const here = path => new URL(path, import.meta.url).pathname
const [program, ...before] = (process.env.DOCKER ?? 'docker').split(' ')
const run = promisify(execFile)
const docker = async (...args) => (await run(program, [...before, ...args])).stdout.trim()
const sleep = ms => new Promise(go => setTimeout(go, ms))
const middle = list => list.toSorted((a, b) => a - b)[Math.floor(list.length / 2)]

const ROUNDS = Number(process.env.ROUNDS ?? 3)
const SECONDS = Number(process.env.SECONDS ?? 8)
const WARM = Number(process.env.WARM ?? 25)
const STARTS = 3
const CONNECTIONS = 60
const MEMORY = '1g'

const APPS = [
  { name: 'Athenna', language: 'Rust', image: 'athenna' },
  { name: 'Laravel Rust', language: 'Rust', image: 'laravel-rust' },
  { name: 'Gin', language: 'Go', image: 'gin' },
  { name: 'ASP.NET Core', language: 'C#', image: 'aspnet' },
  { name: 'Spring Boot', language: 'Java', image: 'spring' },
  { name: 'Fastify', language: 'Node.js', image: 'fastify' },
  { name: 'AdonisJS', language: 'Node.js', image: 'adonis' },
  { name: 'Laravel', language: 'PHP', image: 'laravel-fpm', runs: 'PHP-FPM' },
  { name: 'Laravel Octane', language: 'PHP', image: 'laravel-octane', runs: 'FrankenPHP' },
  { name: 'Django', language: 'Python', image: 'django', runs: 'Gunicorn' },
  { name: 'Rails', language: 'Ruby', image: 'rails', runs: 'Puma' },
  // Only a library of routes: it is in the table, and not in the charts.
  { name: 'Axum', language: 'Rust', image: 'axum', library: true }
].filter(app => !process.env.ONLY || process.env.ONLY.split(',').includes(app.image))

const ROUTES = {
  read: ['http://127.0.0.1:8080/orders/7'],
  write: ['-s', '/tools/write.lua', 'http://127.0.0.1:8080/orders/7/items']
}

const image = app => `athenna-bench/${app.image}`
// The application has one core and the load has the others, so one never takes from the other.
const limits = ['--cpuset-cpus', '0', '--memory', MEMORY]
const tool = (...args) =>
  docker(
    'run',
    '--rm',
    '--network',
    'container:bench',
    '--cpuset-cpus',
    '1-3',
    image({ image: 'tools' }),
    ...args
  )

const load = (route, seconds) =>
  tool(
    'wrk',
    '-t3',
    `-c${CONNECTIONS}`,
    `-d${seconds}s`,
    '--latency',
    '-H',
    'Accept: application/json',
    ...ROUTES[route]
  )

function read(text, app) {
  if (/Non-2xx|Socket errors: connect [1-9]/.test(text))
    throw new Error(`${app.name} failed:\n${text}`)

  const [, time, unit] = text.match(/99%\s+([\d.]+)(us|ms|s)/)

  return {
    rate: Number(text.match(/Requests\/sec:\s+([\d.]+)/)[1]),
    p99: Number(time) * { us: 0.001, ms: 1, s: 1000 }[unit]
  }
}

/** The memory of all the processes of the application, in MB, without the cache of files. */
async function memory() {
  const [, size, unit] = (
    await docker('stats', '--no-stream', '--format', '{{.MemUsage}}', 'bench')
  ).match(/^([\d.]+)(KiB|MiB|GiB)/)

  return (Number(size) * { KiB: 1 / 1024, MiB: 1, GiB: 1024 }[unit] * 1024 * 1024) / 1e6
}

const command = app =>
  JSON.parse(
    execFileSync(program, [
      ...before,
      'inspect',
      '--format',
      '{{json .Config.Cmd}}',
      image(app)
    ]).toString()
  )

async function start(app) {
  return Number(
    await docker(
      'run',
      '--rm',
      ...limits,
      '-v',
      'athenna-bench-tools:/tools',
      '--entrypoint',
      '/tools/ready',
      image(app),
      ...command(app)
    ).then(text => text.split('\n').at(-1))
  )
}

/** Every application must give the same answers, or the numbers mean nothing. */
async function agree(app) {
  const ask = async (path, body) => {
    const text = await tool(
      'curl',
      '-s',
      '-w',
      '\n%{http_code}',
      '-H',
      'Accept: application/json',
      `http://127.0.0.1:8080${path}`,
      ...(body ? ['-H', 'Content-Type: application/json', '-d', JSON.stringify(body)] : [])
    )
    const [answer, status] = [text.slice(0, text.lastIndexOf('\n')), text.split('\n').at(-1)]

    return { status: Number(status), text: answer, json: () => JSON.parse(answer) }
  }

  for (let i = 0; ; i++) {
    const { status } = await ask('/orders/7').catch(() => ({}))

    if (status === 200) break
    if (i === 60) throw new Error(`${app.name} does not answer: ${await docker('logs', 'bench')}`)

    await sleep(500)
  }

  const good = { name: 'Notebook', email: 'ana@example.com', quantity: 2 }
  const order = (await ask('/orders/7')).json()
  const made = await ask('/orders/7/items', good)
  const item = made.json()
  const wrong = [
    { ...good, name: 'N' },
    { ...good, email: 'no' },
    { ...good, quantity: 0 }
  ]
  const same = (a, b) =>
    JSON.stringify(Object.entries(a).sort()) === JSON.stringify(Object.entries(b).sort())

  if (!same(order, { id: 7, status: 'paid', total: 4990 }))
    throw new Error(`${app.name}: ${JSON.stringify(order)}`)
  if (made.status !== 201 || !same(item, { order: 7, ...good }))
    throw new Error(`${app.name}: ${made.status} ${made.text}`)

  for (const body of wrong) {
    const { status, text } = await ask('/orders/7/items', body)

    if (![400, 422].includes(status))
      throw new Error(`${app.name} took ${JSON.stringify(body)}: ${status} ${text}`)
  }
}

const found = new Map(
  APPS.map(app => [app.name, { ready: [], idle: [], busy: [], read: [], write: [] }])
)
const clean = () => docker('rm', '-f', 'bench').catch(() => {})

await clean()

// The tools that measure the start go to a volume, which every image can see.
await docker('run', '--rm', '-v', 'athenna-bench-tools:/tools', image({ image: 'tools' }), 'true')

// Each round goes through all of them, so a slow moment of the computer is not of one only.
for (let round = 1; round <= ROUNDS; round++) {
  for (const app of APPS) {
    const mine = found.get(app.name)

    // The first start reads the program from the disk, so it does not count.
    for (let i = 0; i <= STARTS; i++) {
      const ready = await start(app)

      if (i) mine.ready.push(ready)
    }

    await docker('run', '-d', '--name', 'bench', ...limits, image(app))
    await agree(app)
    await sleep(1000)
    mine.idle.push(await memory())

    for (const route of Object.keys(ROUTES)) {
      await load(route, WARM)

      const loading = load(route, SECONDS)

      await sleep((SECONDS * 1000) / 2)
      mine.busy.push(await memory())
      mine[route].push(read(await loading, app))
    }

    await clean()

    const last = list => Math.round(list.at(-1).rate ?? list.at(-1))

    console.log(
      round,
      app.name,
      `${mine.ready.at(-1)} ms`,
      `${last(mine.idle)}-${last(mine.busy)} MB`,
      last(mine.read),
      last(mine.write)
    )
  }
}

/** How long a program takes to answer after a change of the code, as an agent waits for it. */
function wait(...args) {
  const file = here('./athenna/src/lib.rs')
  const code = readFileSync(file, 'utf8')
  const cargo = () => execFileSync('cargo', args, { cwd: here('./athenna'), stdio: 'pipe' })
  const times = []

  cargo()

  try {
    for (let i = 1; i <= 5; i++) {
      writeFileSync(file, code.replace('"total": 4990', `"total": 4990, "try": ${i}`))

      const from = performance.now()

      cargo()
      times.push(performance.now() - from)
    }
  } finally {
    writeFileSync(file, code)
  }

  return Number((middle(times) / 1000).toFixed(2))
}

const previous = JSON.parse(readFileSync(here('./results.json'), 'utf8'))
const round = (value, digits = 0) => Number(value.toFixed(digits))
const route = runs => ({
  rate: round(middle(runs.map(run => run.rate))),
  p99: round(middle(runs.map(run => run.p99)), 1)
})
const results = {
  date: new Date().toISOString().slice(0, 10),
  machine: process.env.MACHINE ?? previous.machine,
  connections: CONNECTIONS,
  rounds: ROUNDS,
  seconds: SECONDS,
  warm: WARM,
  agent:
    process.env.AGENT === 'no'
      ? previous.agent
      : { check: wait('check', '--quiet'), test: wait('test', '--quiet', '--test', 'orders') },
  apps: await Promise.all(
    APPS.map(async ({ image: _, ...app }) => {
      const mine = found.get(app.name)

      return {
        ...app,
        version: await docker(
          'run',
          '--rm',
          '--entrypoint',
          'cat',
          image({ image: _ }),
          '/version'
        ),
        ready: round(middle(mine.ready)),
        idle: round(middle(mine.idle)),
        busy: round(Math.max(...mine.busy)),
        read: route(mine.read),
        write: route(mine.write)
      }
    })
  )
}

writeFileSync(process.env.OUT ?? here('./results.json'), `${JSON.stringify(results, null, 2)}\n`)
