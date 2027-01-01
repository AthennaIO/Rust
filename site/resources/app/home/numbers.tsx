// What was measured, by `benchmarks/run.mjs`. Nothing here is written by hand: the file of the
// results is the one that the script writes, so a number changes only with a new measure.
import {
  BrainCircuit,
  Fingerprint,
  Gauge,
  Hourglass,
  LifeBuoy,
  ListChecks,
  MemoryStick,
  Rocket,
  Ruler,
  ScanText,
  ShieldCheck,
  Timer
} from 'lucide-react'
import type { CSSProperties, ReactNode } from 'react'
import results from '../../../../benchmarks/results.json'
import { Glyph } from '../shared/glyph'
import { REPOSITORY } from '../shared/links'

const { apps, agent } = results

type App = (typeof apps)[number]

// Axum is a library of routes and not a complete framework, so it is only in the table.
const frameworks = apps.filter(app => !app.library)
const [athenna, ...others] = frameworks
const count = new Intl.NumberFormat('en-US')
const names = new Intl.ListFormat('en-US')
const size = (part: number) => ({ '--part': part }) as CSSProperties

/** Athenna against the best of the others. The same application changes by a few percent from one
 * measure to another, so less than 5% is a tie. */
function against(route: 'read' | 'write') {
  const rate = athenna[route].rate
  const [best] = others.toSorted((a, b) => b[route].rate - a[route].rate)
  const percent = Math.round((rate / best[route].rate - 1) * 100)

  if (Math.abs(percent) < 5) return `Athenna ties with ${best.name}`
  if (percent > 0) return `Athenna answers ${percent}% more than ${best.name}, the second one`

  return `ahead of Athenna, ${names.format(others.filter(app => app[route].rate > rate).map(app => app.name))}`
}

function Card({
  icon,
  title,
  text,
  className = '',
  children
}: {
  icon: typeof Gauge
  title: string
  text: ReactNode
  className?: string
  children: ReactNode
}) {
  return (
    <article className={`stat ${className}`}>
      <h4>
        <Glyph of={icon} />
        {title}
      </h4>
      <p>{text}</p>
      {children}
    </article>
  )
}

/** One bar for each framework, the best first. The one of Athenna has the color. */
function Bars({
  value,
  unit = '',
  more = false
}: {
  value: (app: App) => number
  unit?: string
  /** A bigger value is better. */
  more?: boolean
}) {
  const sorted = frameworks.toSorted((a, b) => (value(a) - value(b)) * (more ? -1 : 1))
  const top = Math.max(...frameworks.map(value))

  return (
    <ul className="bars">
      {sorted.map(app => (
        <li key={app.name} className={app === athenna ? 'own' : undefined}>
          <span>{app.name}</span>
          <i>
            <b style={size(value(app) / top)} />
          </i>
          <em>
            {count.format(value(app))}
            {unit}
          </em>
        </li>
      ))}
    </ul>
  )
}

/** What Athenna does in each request of the measure, as `benchmarks/athenna` leaves it. */
const ON = [
  [ShieldCheck, 'Security headers', 'The ones that protect a JSON, in every answer.'],
  [Fingerprint, 'Request id', 'In every answer, and in a span that gives it to every log.'],
  [
    ListChecks,
    'Validation',
    'The path of every request and the body of each write, with the error of each field.'
  ],
  [Hourglass, 'Time limits', '30 seconds for the method, and no slow client holds a connection.'],
  [Ruler, 'Size limits', 'For the body, the headers and each part of the path.'],
  [LifeBuoy, 'Safe failures', 'A panic becomes an answer 500, and the server goes on.']
] as const

/** The state that Athenna was measured in, before its numbers. */
function State() {
  return (
    <div className="state">
      <h4>Measured as it runs in production</h4>
      <p>
        This is how a new project runs, with routes that validate what they receive. We turned
        nothing in this list off to win.
      </p>
      <ul>
        {ON.map(([icon, title, text]) => (
          <li key={title}>
            <Glyph of={icon} />
            <span>
              <b>{title}</b>
              {text}
            </span>
          </li>
        ))}
      </ul>
      <p>
        <b>What was off.</b> In every application: the log of each request, the sessions, the login
        and the database. In Athenna, the limit of requests too, because it would refuse the load.
      </p>
    </div>
  )
}

function Table() {
  return (
    <details className="proof">
      <summary>See every number and how it was measured</summary>
      <p>
        Measured on {results.date}, on {results.machine}. Each application is the same two routes,
        one that reads and one that validates a body of JSON, in the mode of production, in a
        container with one core. {results.connections} connections for {results.seconds} seconds,
        after {results.warm} seconds to warm up, {results.rounds} times each, and the table has the
        median. The log of each request, the sessions and the database are off in all of them. The
        ones in Rust and in Go are built with a profile of a short run, as{' '}
        <a href="/docs/deployment#building-with-a-profile">our guide teaches</a>: .NET and Java do
        the same by themselves while they run. Axum is a library of routes, and it shows what the rest of Athenna costs. What your agent waits
        for is the build of development, and not the one of production.{' '}
        <a href={`${REPOSITORY}/tree/develop/benchmarks`}>Run it on your computer</a>.
      </p>
      <div className="table" tabIndex={0}>
        <table>
          <thead>
            <tr>
              <th>Application</th>
              <th>Runs on</th>
              <th>Starts in</th>
              <th>Memory at rest</th>
              <th>Memory under load</th>
              <th>Reads a second</th>
              <th>Writes a second</th>
            </tr>
          </thead>
          <tbody>
            {apps.map(app => (
              <tr key={app.name}>
                <th>
                  {app.name} {app.version}
                </th>
                <td>{app.runs ? `${app.language}, ${app.runs}` : app.language}</td>
                <td>{count.format(app.ready)} ms</td>
                <td>{app.idle} MB</td>
                <td>{app.busy} MB</td>
                <td>{count.format(app.read.rate)}</td>
                <td>{count.format(app.write.rate)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </details>
  )
}

export type NumbersProps = {
  pages: number
  examples: number
  /** The size of `llms.txt`, and of a page as Markdown on average, in KB. */
  index: number
  page: number
}

export function Numbers({ pages, examples, index, page }: NumbersProps) {
  const [second] = others.toSorted((a, b) => a.busy - b.busy)

  return (
    <section className="sec" id="numbers">
      <div className="in">
        <h2>
          Light for your agent,
          <br />
          light for your server
        </h2>
        <p className="lead">
          An agent pays for what it reads and for how long it waits. A server pays for memory and
          time. We measured all of them, and you can run the same script.
        </p>
        <h3 className="who">What your agent spends</h3>
        <div className="stats">
          <Card
            icon={ScanText}
            title="To know the whole framework"
            text={
              <>
                <a href="/llms.txt">llms.txt</a> has the summary of all {pages} pages. The agent
                opens only the one it needs, about {page} KB of Markdown.
              </>
            }
          >
            <strong>
              {index} <small>KB</small>
            </strong>
            <div className="cells" aria-hidden="true">
              {[...Array(pages)].map((_, i) => (
                <i key={i} style={{ '--i': i } as CSSProperties} />
              ))}
            </div>
          </Card>
          <Card
            icon={Timer}
            title="To know that the code is wrong"
            text="From a change in a route to the answer of the compiler, with the line and how to fix it."
          >
            <strong>
              {agent.check} <small>s</small>
            </strong>
            <Loop seconds={agent.check} steps={['Change', 'cargo check', 'Answer']} />
          </Card>
          <Card
            icon={BrainCircuit}
            title="To know that it works"
            text={`From the same change to the tests of the route, which go through the middleware and the validation. All ${examples} examples of the guide are compiled too.`}
          >
            <strong>
              {agent.test} <small>s</small>
            </strong>
            <Loop seconds={agent.test} steps={['Change', 'cargo test', 'Pass']} />
          </Card>
        </div>
        <h3 className="who">What your server spends</h3>
        <State />
        <div className="stats">
          <Card
            icon={MemoryStick}
            title="Memory under load"
            text={`${second.name}, the second one, takes ${(second.busy / athenna.busy).toFixed(1)} times as much. A small machine is enough.`}
          >
            <Bars value={app => app.busy} unit=" MB" />
          </Card>
          <Card
            icon={Rocket}
            title="Time to start"
            text="From the command to the first answer. It is what a new server, a deploy or a cold start waits for."
          >
            <Bars value={app => app.ready} unit=" ms" />
          </Card>
          <Card
            icon={Gauge}
            title="Requests a second, on one core"
            text={`A route that validates a body of JSON: ${against('write')}. On the route that only reads, ${against('read')}.`}
          >
            <Bars value={app => app.write.rate} more />
          </Card>
        </div>
        <Table />
      </div>
    </section>
  )
}

/** A dot that takes the measured time to go from the change to the answer. */
function Loop({ seconds, steps }: { seconds: number; steps: string[] }) {
  return (
    <div className="loop" style={{ '--time': `${seconds}s` } as CSSProperties} aria-hidden="true">
      <i />
      {steps.map(step => (
        <span key={step}>{step}</span>
      ))}
    </div>
  )
}
