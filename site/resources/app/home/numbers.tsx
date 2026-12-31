// What was measured, by `benchmarks/run.mjs`. Nothing here is written by hand: the file of the
// results is the one that the script writes, so a number changes only with a new measure.
import { BrainCircuit, Gauge, MemoryStick, Rocket, ScanText, Timer } from 'lucide-react'
import type { CSSProperties, ReactNode } from 'react'
import results from '../../../../benchmarks/results.json'
import { Glyph } from '../shared/glyph'
import { REPOSITORY } from '../shared/links'

const { apps, agent } = results
const [athenna, ...others] = apps
const count = new Intl.NumberFormat('en-US')
const most = (value: (app: (typeof apps)[number]) => number) => Math.max(...apps.map(value))
const size = (part: number) => ({ '--part': part }) as CSSProperties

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

/** One bar for each application. The one of Athenna has the color, the others are gray. */
function Bars({
  value,
  unit = ''
}: {
  value: (app: (typeof apps)[number]) => number
  unit?: string
}) {
  const top = most(value)

  return (
    <ul className="bars">
      {apps.map(app => (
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

/** Circles with the area of each value. */
function Circles() {
  const top = most(app => app.busy)

  return (
    <ul className="circles">
      {apps.map(app => (
        <li key={app.name} className={app === athenna ? 'own' : undefined}>
          <i style={size(Math.sqrt(app.busy / top))} />
          <em>{app.busy} MB</em>
          <span>{app.name}</span>
        </li>
      ))}
    </ul>
  )
}

function Table() {
  return (
    <details className="proof">
      <summary>See every number and how it was measured</summary>
      <p>
        Measured on {results.date}, on {results.machine}, with Node.js {results.node}. Each
        application is the same two routes, one that reads and one that validates a body of JSON, in
        the mode of production and on one core. {results.connections} connections for{' '}
        {results.seconds} seconds, {results.rounds} times each, and the table has the median. The
        limit of requests and the log of each request are off in Athenna, as the others do not have
        them. <a href={`${REPOSITORY}/tree/develop/benchmarks`}>Run it on your computer</a>.
      </p>
      <div className="table" tabIndex={0}>
        <table>
          <thead>
            <tr>
              <th>Application</th>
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
                <td>{app.ready} ms</td>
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
  const lightest = Math.min(...others.map(app => app.busy))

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
        <div className="stats">
          <Card
            icon={MemoryStick}
            title="Memory under load"
            text={`${Math.floor(lightest / athenna.busy)} times less than the lightest of the others, so a small machine is enough.`}
          >
            <Circles />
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
            text="A route that validates the body and answers JSON. More is better."
          >
            <Bars value={app => app.write.rate} />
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
