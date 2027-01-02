// What a server spends, measured by `benchmarks/run.mjs`. Every number and every comparison comes
// from the file that the script writes.
import {
  BookOpen,
  Fingerprint,
  Hourglass,
  LifeBuoy,
  ListChecks,
  MemoryStick,
  PencilLine,
  Rocket,
  Ruler,
  ShieldCheck
} from 'lucide-react'
import type { CSSProperties } from 'react'
import results from '../../../../benchmarks/results.json'
import { Glyph } from '../shared/glyph'
import { REPOSITORY } from '../shared/links'

const { apps } = results

type App = (typeof apps)[number]

// Axum is a library of routes and not a complete framework, so it is only in the table.
const frameworks = apps.filter(app => !app.library)
const [athenna, ...others] = frameworks
const count = new Intl.NumberFormat('en-US')
const names = new Intl.ListFormat('en-US')

// From Simple Icons (CC0). The one of Gin is CC BY 4.0, from github.com/gin-gonic/logo.
const LOGOS = import.meta.glob<string>('../frameworks/*.svg', {
  eager: true,
  import: 'default',
  query: '?raw'
})

/** The logo of each framework, and its official color. Fastify is black: it takes the text color. */
const MARKS: Record<string, { logo: string; color?: string }> = {
  'Laravel Rust': { logo: 'laravel', color: '#ff2d20' },
  'Laravel PHP': { logo: 'laravel', color: '#ff2d20' },
  'ASP.NET Core': { logo: 'dotnet', color: '#512bd4' },
  'Spring Boot': { logo: 'springboot', color: '#6db33f' },
  Gin: { logo: 'gin', color: '#008ecf' },
  Fastify: { logo: 'fastify' },
  AdonisJS: { logo: 'adonisjs', color: '#5a45ff' },
  Django: { logo: 'django', color: '#092e20' },
  Rails: { logo: 'rubyonrails', color: '#d30001' }
}

/** The shapes, once in the page: each chart only points to them. */
function Shapes() {
  return (
    <svg width="0" height="0" style={{ position: 'absolute' }} aria-hidden="true">
      {[...new Set(Object.values(MARKS).map(mark => mark.logo))].map(logo => (
        <symbol key={logo} id={`logo-${logo}`} viewBox="0 0 24 24">
          <path d={LOGOS[`../frameworks/${logo}.svg`].match(/ d="([^"]+)"/)?.[1]} />
        </symbol>
      ))}
    </svg>
  )
}

function Logo({ app }: { app: App }) {
  if (app === athenna) return <img src="/public/images/minerva-96.png" alt="" />

  const mark = MARKS[app.name]
  if (!mark) return null

  return (
    <svg style={{ '--mark': mark.color } as CSSProperties} aria-hidden="true">
      <use href={`#logo-${mark.logo}`} />
    </svg>
  )
}

type Measure = {
  id: string
  icon: typeof Rocket
  title: string
  unit?: string
  /** What Athenna is when it wins: "3× lighter". */
  word: string
  /** A bigger value is better. */
  more?: boolean
  value: (app: App) => number
  /** The title of its chart. */
  headline: string
  text: string
}

const MEASURES: Measure[] = [
  {
    id: 'reads',
    icon: BookOpen,
    title: 'Reads a second',
    word: 'faster',
    more: true,
    value: app => app.read.rate,
    headline: 'Fast by default',
    text: 'A route that validates its path and answers JSON, on one core.'
  },
  {
    id: 'writes',
    icon: PencilLine,
    title: 'Writes a second',
    word: 'faster',
    more: true,
    value: app => app.write.rate,
    headline: 'Built to take the load',
    text: 'A route that receives JSON and validates each field, on one core.'
  },
  {
    id: 'memory',
    icon: MemoryStick,
    title: 'Memory under load',
    unit: 'MB',
    word: 'lighter',
    value: app => app.busy,
    headline: 'Light under pressure',
    text: 'What the server holds while it answers. With less, a small machine is enough.'
  },
  {
    id: 'start',
    icon: Rocket,
    title: 'Time to start',
    unit: 'ms',
    word: 'faster',
    value: app => app.ready,
    headline: 'Starts in a blink',
    text: 'From the command to the first answer: what a deploy or a cold start waits for.'
  }
]

/** How many times better Athenna is. Below 1, the other one is ahead. */
const ratio = ({ value, more }: Measure, app: App) =>
  more ? value(athenna) / value(app) : value(app) / value(athenna)

// The same application changes by a few percent from one measure to another.
const ties = (times: number) => Math.abs(times - 1) < 0.05

const times = (n: number) => `${n < 10 ? Number(n.toFixed(1)) : count.format(Math.round(n))}×`

/** Athenna against the best of the others. */
function against(measure: Measure) {
  const ahead = others.filter(app => ratio(measure, app) <= 0.95)
  if (ahead.length) return `Behind ${names.format(ahead.map(app => app.name))}`

  const [best] = others.toSorted((a, b) => ratio(measure, a) - ratio(measure, b))
  const gain = ratio(measure, best)
  if (ties(gain)) return `Ties with ${best.name}`
  if (measure.more && gain < 2) return `${Math.round((gain - 1) * 100)}% more than ${best.name}`

  return `${times(gain)} ${measure.word} than ${best.name}`
}

function versus(measure: Measure, app: App) {
  const gain = ratio(measure, app)
  if (ties(gain)) return 'a tie'

  return gain > 1 ? `${times(gain)} ${measure.word}` : 'ahead'
}

/** One bar for each framework, the best first. */
function Bars({ measure }: { measure: Measure }) {
  const { value, unit, more } = measure
  const sorted = frameworks.toSorted((a, b) => (value(a) - value(b)) * (more ? -1 : 1))
  const top = Math.max(...frameworks.map(value))

  return (
    <ul className="bars">
      {sorted.map(app => (
        <li key={app.name} className={app === athenna ? 'own' : undefined}>
          <span>
            <Logo app={app} />
            {app.name}
          </span>
          <i>
            <b style={{ '--part': value(app) / top } as CSSProperties} />
          </i>
          <em>
            {count.format(value(app))} {unit}
          </em>
          {app !== athenna && <small>{versus(measure, app)}</small>}
        </li>
      ))}
    </ul>
  )
}

/** The four results, always in sight. Each one opens its chart. */
function Board() {
  return (
    <div className="board">
      <Shapes />
      <div className="picks" role="tablist" aria-label="What was measured">
        {MEASURES.map((measure, index) => (
          <button
            key={measure.id}
            type="button"
            role="tab"
            id={`pick-${measure.id}`}
            aria-controls={`chart-${measure.id}`}
            aria-selected={index === 0}
            tabIndex={index ? -1 : undefined}
          >
            <span>
              <Glyph of={measure.icon} />
              {measure.title}
            </span>
            <strong>
              {count.format(measure.value(athenna))}
              {measure.unit && <small> {measure.unit}</small>}
            </strong>
            <em>{against(measure)}</em>
          </button>
        ))}
      </div>
      <div className="charts">
        {MEASURES.map((measure, index) => (
          <div
            key={measure.id}
            className={index ? undefined : 'on'}
            role="tabpanel"
            id={`chart-${measure.id}`}
            aria-labelledby={`pick-${measure.id}`}
          >
            <h4>{measure.headline}</h4>
            <p>{measure.text}</p>
            <span className="key">Athenna is</span>
            <Bars measure={measure} />
          </div>
        ))}
      </div>
    </div>
  )
}

/** What Athenna does in each request of the measure, as `benchmarks/athenna` leaves it. */
const ON = [
  [ShieldCheck, 'Security headers', 'The ones that protect a JSON, in every answer.'],
  [Fingerprint, 'Request id', 'In every answer, and in a span that gives it to every log.'],
  [
    ListChecks,
    'Validation',
    'Of every path and of the body of each write, with the error of each field.'
  ],
  [Hourglass, 'Time limits', '30 seconds for the method, and no slow client holds a connection.'],
  [Ruler, 'Size limits', 'For the body, the headers and each part of the path.'],
  [LifeBuoy, 'Safe failures', 'A panic becomes an answer 500, and the server goes on.']
] as const

function State() {
  return (
    <div className="state">
      <h4>Measured with the protections on</h4>
      <ul>
        {ON.map(([icon, title]) => (
          <li key={title}>
            <Glyph of={icon} />
            {title}
          </li>
        ))}
      </ul>
    </div>
  )
}

function Proof() {
  return (
    <details className="proof">
      <summary>See every number and how it was measured</summary>
      <dl>
        <div>
          <dt>Machine</dt>
          <dd>
            {results.machine[0].toUpperCase() + results.machine.slice(1)}, on {results.date}. Each
            application runs in the mode of production, in a container with one core.
          </dd>
        </div>
        <div>
          <dt>Load</dt>
          <dd>
            {results.connections} connections for {results.seconds} seconds, after {results.warm}{' '}
            seconds to warm up. {results.rounds} times each, and the table has the median.
          </dd>
        </div>
        <div>
          <dt>Build</dt>
          <dd>
            The ones in Rust and in Go use a profile of a short run, as{' '}
            <a href="/docs/deployment#building-with-a-profile">our guide teaches</a>. .NET and Java
            do the same by themselves while they run.
          </dd>
        </div>
        <div>
          <dt>Off</dt>
          <dd>
            In every application: the log of each request, the sessions, the login and the database.
            In Athenna, the limit of requests too, because it would refuse the load.
          </dd>
        </div>
        <div className="all">
          <dt>On in Athenna</dt>
          <dd>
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
          </dd>
        </div>
      </dl>
      <div className="table" tabIndex={0}>
        <table>
          <thead>
            <tr>
              <th>Application</th>
              <th>Reads a second</th>
              <th>Writes a second</th>
              <th>Memory under load</th>
              <th>Memory at rest</th>
              <th>Starts in</th>
            </tr>
          </thead>
          <tbody>
            {apps.map(app => (
              <tr key={app.name} className={app === athenna ? 'own' : undefined}>
                <th>
                  {app.name} {app.version}
                  <small>
                    {app.runs ? `${app.language}, ${app.runs}` : app.language}
                    {app.library && ', only a library of routes'}
                  </small>
                </th>
                <td>{count.format(app.read.rate)}</td>
                <td>{count.format(app.write.rate)}</td>
                <td>{app.busy} MB</td>
                <td>{app.idle} MB</td>
                <td>{count.format(app.ready)} ms</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p>
        Axum is a library and not a framework: it shows what the rest of Athenna costs.{' '}
        <a href={`${REPOSITORY}/tree/develop/benchmarks`}>Run it on your computer</a>.
      </p>
    </details>
  )
}

export function Server() {
  return (
    <>
      <h3 className="who">What your server spends</h3>
      <Board />
      <State />
      <Proof />
    </>
  )
}
