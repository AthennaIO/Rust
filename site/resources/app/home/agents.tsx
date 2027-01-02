import {
  BookOpenText,
  CircleCheck,
  Lightbulb,
  Map,
  MessageCircleQuestion,
  Signpost,
  Sparkles,
  UsersRound
} from 'lucide-react'
import { Glyph } from '../shared/glyph'
import { Owl } from '../shared/owl'

function Session() {
  return (
    <div className="chat">
      <header>
        <b>Coding agent</b>
        <span>Example session</span>
      </header>
      <ol>
        <li className="ask">Add an endpoint that shows one user, with a test.</li>
        <li className="did">
          <span>
            Read <code>controllers.md</code>, <code>service-container.md</code> and{' '}
            <code>http-tests.md</code>
          </span>
        </li>
        <li className="did">
          <span>
            Wrote <code>UserController::show</code>, its route and a test
          </span>
        </li>
        <li>
          <pre className="no">
            <b>error[E0277]</b>
            {
              ': `Users` is not a service\nnote: put `#[service]` on the struct, or on a function that creates it'
            }
          </pre>
        </li>
        <li className="did">
          <span>
            Put <code>#[service]</code> on <code>Users</code>
          </span>
        </li>
        <li>
          <pre className="yes">
            <b>PASS</b> shows_one_user
          </pre>
        </li>
        <li className="did">
          <span>
            Done. <code>GET /users/:id</code> answers with the user, and 404 when there is none.
          </span>
        </li>
      </ol>
    </div>
  )
}

/** What the person sees while the reviewers read. */
function Review() {
  return (
    <div className="chat">
      <header>
        <b>Coding agent</b>
        <span>Example review</span>
      </header>
      <ol>
        <li className="ask">Review my change.</li>
        <li className="did">
          <span>Started five reviewers, each one with its subject</span>
        </li>
        <li>
          <ul className="crew">
            <li>
              <b>Access</b> who can see and do each thing
            </li>
            <li>
              <b>Attack</b> what somebody could send
            </li>
            <li>
              <b>Data</b> two requests at the same time
            </li>
            <li>
              <b>Performance</b> what grows with your users
            </li>
            <li>
              <b>Quality</b> tests and what was asked for
            </li>
          </ul>
        </li>
        <li className="did">
          <span>Started one more, which tries to prove each finding wrong</span>
        </li>
        <li>
          <pre className="no">
            <b>important</b>
            {
              ' src/services/orders.rs:21\nAnyone with a login can read the order of another person.'
            }
          </pre>
        </li>
        <li className="did">
          <span>
            Filtered the order by its owner, with a test that failed before.{' '}
            <code>athenna check</code> passed.
          </span>
        </li>
      </ol>
    </div>
  )
}

/** What `athenna agents` puts in the project. */
function Team() {
  return (
    <div className="in team">
      <h3>A whole way of working, in one command</h3>
      <p className="lead">
        <code>athenna agents</code> prepares your project for Claude Code, Codex and OpenCode. It is
        free, and it uses the account that you already have.
      </p>
      <div className="duo flip">
        <Review />
        <ul className="gives">
          <li>
            <Glyph of={Sparkles} />
            <b>Rules and skills that come with it</b>
            <p>
              Where each thing goes, who may see a record, what to test, and how to grow. The agent
              opens each one <a href="/docs/coding-with-ai-agents">when it needs it</a>.
            </p>
          </li>
          <li>
            <Glyph of={UsersRound} />
            <b>A review before yours</b>
            <p>
              Security comes first, and you see each reviewer work.{' '}
              <a href="/docs/code-review">Nothing reaches the pull request</a> before you choose it.
            </p>
          </li>
          <li>
            <Glyph of={Map} />
            <b>Less to read, less to pay</b>
            <p>
              A <a href="/docs/project-map">map of the project</a> without an AI. In Claude Code, a
              helper in a small model also reads the code for the large one.
            </p>
          </li>
          <li>
            <Glyph of={MessageCircleQuestion} />
            <b>It asks when the choice is yours</b>
            <p>
              A rule of the business is a question to you, and not a guess. The{' '}
              <a href="/docs/code-quality">lint</a> stops the rest of the slop.
            </p>
          </li>
        </ul>
      </div>
    </div>
  )
}

/** The lines of code that pass by, and the owl that reads them. `home.js` moves them. */
function Watch() {
  return (
    <div className="watch">
      <div className="in">
        <div className="t">
          <h3>Someone is always reading</h3>
          <p>
            Routes, services and rules are checked before the program exists. A mistake stops in the
            editor, whoever wrote it.
          </p>
        </div>
        <div className="peek">
          <Owl />
        </div>
      </div>
      <div className="lanes" aria-hidden="true">
        {[1, 2, 3].map(lane => (
          <div key={lane} className="lane">
            <div className="run" />
          </div>
        ))}
      </div>
      <div className="say" aria-hidden="true" />
    </div>
  )
}

export function Agents({ pages, examples }: { pages: number; examples: number }) {
  return (
    <section className="sec agents" id="agents">
      <div className="in">
        <h2>
          Your agent will not
          <br />
          have to guess
        </h2>
        <p className="lead">
          Athenna is made to be developed with coding agents. The answer is easy to find, the
          compiler corrects the mistakes, and a review looks for what is left.
        </p>
        <div className="duo">
          <ul className="gives">
            <li>
              <Glyph of={BookOpenText} />
              <b>Docs in the format agents read</b>
              <p>
                An index in <a href="/llms.txt">llms.txt</a>, the whole guide in{' '}
                <a href="/llms-full.txt">llms-full.txt</a>, and each of the {pages} pages as
                Markdown: put <code>.md</code> at the end of its address.
              </p>
            </li>
            <li>
              <Glyph of={CircleCheck} />
              <b>Examples that are true</b>
              <p>
                All {examples} Rust examples of the guide are compiled with our tests, so an agent
                never copies an API that is gone.
              </p>
            </li>
            <li>
              <Glyph of={Signpost} />
              <b>One way to do each thing</b>
              <p>
                The same conventions in every package. What it learns in one page works in the next.
              </p>
            </li>
            <li>
              <Glyph of={Lightbulb} />
              <b>Errors that say how to fix them</b>
              <p>
                The compiler answers in seconds, and Athenna writes the next step in the message.
              </p>
            </li>
          </ul>
          <Session />
        </div>
      </div>
      <Team />
      <Watch />
    </section>
  )
}
