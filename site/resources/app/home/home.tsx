import { BookOpen, Bot } from 'lucide-react'
import type { ReactNode } from 'react'
import { iconOf } from '../docs/icons'
import { GitHub, Glyph } from '../shared/glyph'
import { Icon } from '../shared/icon'
import { DISCORD, REPOSITORY, START } from '../shared/links'
import { Owl, OwlColors } from '../shared/owl'
import { Search } from '../shared/search'
import { Sponsors } from '../shared/sponsors'
import { ThemeButton } from '../shared/theme'
import { Agents } from './agents'
import { Brands } from './brands'
import { Examples } from './examples'
import { Numbers, type NumbersProps } from './numbers'
import {
  Api,
  Bot as BotScene,
  Clock,
  Consumer,
  Desktop,
  Globe,
  Graph,
  Library,
  Loop,
  Realtime,
  Rpc,
  Serverless,
  Terminal,
  Tools,
  Worker
} from './scenes'

export type HomeProps = NumbersProps

const KINDS = [
  [Api, 'APIs and sites', 'JSON, templates or React, with sessions and OpenAPI.', 'Ready'],
  [Clock, 'Scheduled tasks', 'Work that runs at its time, declared in the code.', 'Coming next'],
  [Worker, 'Workers', 'Jobs from a queue, away from the request.', 'Coming next'],
  [Tools, 'MCP servers', 'Your application as tools that an agent can call.', 'Coming next'],
  [Loop, 'AI agents', 'Agents that use your services as tools, and remember.', 'Planned'],
  [Consumer, 'Event consumers', 'Many services read one event, from Kafka or NATS.', 'Planned'],
  [Realtime, 'Real time', 'WebSockets for chats, presence and live screens.', 'Ready'],
  [Graph, 'GraphQL', 'Each screen asks only for the fields it shows.', 'Planned'],
  [Rpc, 'RPC', 'Typed calls between services, with gRPC and its contracts.', 'Planned'],
  [Serverless, 'Serverless', 'The same routes, unchanged, on AWS Lambda.', 'Ready'],
  [Globe, 'Edge and WASM', 'WebAssembly on Cloudflare Workers, close to each visitor.', 'Planned'],
  [
    Desktop,
    'Desktop apps',
    'Your services and your React pages in one app, with Tauri.',
    'Planned'
  ],
  [
    Terminal,
    'Command line tools',
    'Commands with arguments, questions and their own help.',
    'Ready'
  ],
  [
    Library,
    'SDKs and libraries',
    'Take only the HTTP client, the validation or another package.',
    'Ready'
  ],
  [BotScene, 'Bots', 'Commands and answers on Discord, Telegram and Slack.', 'Planned']
] as const

const KIT = [
  [
    'Routing',
    'routing',
    'Groups, resources, names and middleware in one file you can read at a glance.'
  ],
  ['Validation', 'validation', 'Rules on a struct. Your code only sees data that passed.'],
  ['Sessions and cookies', 'http-session', 'Encrypted, and protected against CSRF.'],
  [
    'API documentation',
    'openapi-and-swagger',
    'OpenAPI 3.1 and Swagger UI, written from your routes.'
  ],
  ['Views', 'edge-templates', 'Edge templates with layouts and components.'],
  [
    'React and Vite',
    'asset-bundling',
    'Hot reload while you work, and pages rendered in the server.'
  ],
  ['Cache', 'cache', 'Memory or Redis behind the same calls, with atomic locks.'],
  ['File storage', 'file-storage', 'A local folder, Amazon S3, R2 or MinIO, with one API.'],
  [
    'Service container',
    'service-container',
    'Ask for a service in a field and receive it, or its fake in a test.'
  ],
  [
    'Artisan console',
    'artisan-console',
    'Your own commands, with the services and settings of the app.'
  ],
  ['Logging', 'logging', 'Files, the console, Slack, Discord or Telegram.'],
  ['Testing', 'http-tests', 'Call your routes with no server, and mock any service.']
]

const QUESTIONS: [string, ReactNode][] = [
  [
    'What can I build with it?',
    'Today: APIs, sites, React applications, real time with WebSockets, command line tools and serverless functions. Workers, scheduled tasks and MCP servers come next, and AI agents, event consumers, GraphQL, RPC, desktop apps, the edge and bots are planned. They share the same services, settings and tests.'
  ],
  [
    'Do I need to know Rust well?',
    'It helps, but you can start before that. The everyday code is routes, structs and short methods, and an agent can write the first version while the compiler checks it. If you know Laravel or AdonisJS, the names will be familiar.'
  ],
  [
    'Which coding agents does it work with?',
    <>
      Any that can read a web page or a file, such as Claude Code, Cursor, Codex and GitHub Copilot.
      Give yours the address of <a href="/llms.txt">llms.txt</a>, or use the copy button on any page
      of the docs. For Claude Code, Codex and OpenCode, <code>athenna agents</code> also writes the
      rules, the skills and the helpers: see{' '}
      <a href="/docs/coding-with-ai-agents">Coding with AI Agents</a>.
    </>
  ],
  [
    'Where can I deploy it?',
    <>
      On your own server, in a container or on AWS Lambda. Your application compiles to a single
      program that you place next to its public files. See <a href="/docs/deployment">Deployment</a>
      .
    </>
  ],
  [
    'Can I take only some packages?',
    <>
      Yes. Each package is a feature of the <code>athenna</code> crate, and what you leave out is
      not compiled.
    </>
  ],
  [
    'Is it free?',
    <>
      Yes, open source under the MIT license. The code is on <a href={REPOSITORY}>GitHub</a>.
    </>
  ]
]

const SUGGESTIONS = [
  ['session', 'sessions'],
  ['upload', 'uploads'],
  ['rate limit', 'rate limits'],
  ['mock', 'mocks']
]

function Header() {
  return (
    <header className="nav">
      <a className="brand" href="#top">
        <Owl />
        Athenna
      </a>
      <span className="space" />
      <a className="wide" href={START}>
        <Glyph of={BookOpen} />
        Docs
      </a>
      <a className="wide" href="#agents">
        <Glyph of={Bot} />
        For agents
      </a>
      <ThemeButton />
      <a className="wide" href={REPOSITORY}>
        <GitHub />
        GitHub
      </a>
      <button type="button" data-find="">
        <Icon name="search" />
        Search
        <kbd className="wide k">⌘K</kbd>
      </button>
    </header>
  )
}

function Actions() {
  return (
    <div className="acts">
      <a className="btn" href={START}>
        Read the docs
        <Icon name="arrow" />
      </a>
      <button type="button" className="btn line copy-prompt" data-prompt="">
        <Icon name="prompt" />
        <span className="lbl">Copy prompt for your agent</span>
      </button>
    </div>
  )
}

function Hero() {
  return (
    <section className="hero">
      <div className="in">
        <div className="words">
          <h1>
            <span>One framework for</span>{' '}
            <span>
              everything <em>you and</em>
            </span>{' '}
            <span>
              <em>your agents</em> build
            </span>
          </h1>
          <p className="late">
            APIs, sites, command line tools, serverless functions and more, on the same foundation
            in Rust. Pleasant to write by hand, and consistent enough for a coding agent to get
            right.
          </p>
          <div className="late">
            <Actions />
            <button type="button" className="seek" data-find="">
              <Icon name="search" />
              <span>Search the docs</span>
              <kbd className="k">⌘K</kbd>
            </button>
            <div className="try">
              <span>Try</span>
              {SUGGESTIONS.map(([query, text]) => (
                <button key={query} type="button" data-find={query}>
                  {text}
                </button>
              ))}
            </div>
          </div>
        </div>
        <div className="big">
          <Owl />
        </div>
      </div>
    </section>
  )
}

function Kinds() {
  return (
    <section className="sec" id="kinds">
      <div className="in">
        <h2>
          One foundation,
          <br />
          many applications
        </h2>
        <p className="lead">
          Your services, settings, logs and tests stay the same. What changes is how the application
          starts, so one project can have several of these.
        </p>
        <ul className="kinds">
          {KINDS.map(([Scene, name, text, state]) => (
            <li key={name}>
              <Scene />
              <b>{name}</b>
              <span>{text}</span>
              <i className={state === 'Ready' ? 'yes' : undefined}>{state}</i>
            </li>
          ))}
        </ul>
      </div>
    </section>
  )
}

function Kit() {
  return (
    <section className="sec next" id="kit">
      <div className="in">
        <h2>
          What an application needs,
          <br />
          already working together
        </h2>
        <p className="lead">
          Every package comes from the same place, follows the same conventions and is tested with
          the others. You choose the ones you use, and the rest is never compiled.
        </p>
        <div className="kit">
          {KIT.map(([name, slug, text]) => (
            <a key={slug} href={`/docs/${slug}`}>
              <Glyph of={iconOf(slug)} />
              <b>{name}</b>
              <span>{text}</span>
            </a>
          ))}
        </div>
        <p className="soon">Coming next: database, queues, events and mail.</p>
      </div>
    </section>
  )
}

export function Home(numbers: HomeProps) {
  const { pages, examples } = numbers

  return (
    <>
      <OwlColors />
      <a className="skip" href="#kinds">
        Skip to the content
      </a>
      <Header />
      <main id="top">
        <Hero />
        <Brands />
        <Kinds />
        <Kit />
        <Examples />
        <Agents pages={pages} examples={examples} />
        <Numbers {...numbers} />
        <section className="sec">
          <div className="in faq">
            <div>
              <h2>Good to know</h2>
            </div>
            <div>
              {QUESTIONS.map(([question, answer], index) => (
                <details key={question} open={index === 0}>
                  <summary>{question}</summary>
                  <p>{answer}</p>
                </details>
              ))}
            </div>
          </div>
        </section>
        <section className="sec next" id="sponsors">
          <div className="in back">
            <div>
              <h2>Sponsors</h2>
              <p className="lead">The companies behind Athenna. Yours can be here too.</p>
            </div>
            <Sponsors company />
          </div>
        </section>
        <section className="end">
          <div className="in">
            <h2>
              Ship it and
              <br />
              sleep well
            </h2>
            <p>Start with one route, or let your agent start it for you.</p>
            <Actions />
          </div>
          <div className="nest">
            <span className="zzz" aria-hidden="true">
              <i>z</i>
              <i>z</i>
              <i>z</i>
            </span>
            <Owl />
          </div>
        </section>
      </main>
      <footer className="foot">
        <div className="in">
          <span>Athenna, open source under the MIT license</span>
          <a href={START}>Docs</a>
          <a href="/llms.txt">llms.txt</a>
          <a href={REPOSITORY}>GitHub</a>
          <a href={DISCORD}>Discord</a>
        </div>
      </footer>
      <Search />
    </>
  )
}
