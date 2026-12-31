import { BookOpenText, CircleCheck, Lightbulb, Signpost } from 'lucide-react'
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
      <div className="in duo">
        <div>
          <h2>
            Your agent will not
            <br />
            have to guess
          </h2>
          <p className="lead">
            Agents write good code when the framework is predictable and the answer is easy to find.
            Athenna is built around both.
          </p>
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
        </div>
        <Session />
      </div>
      <Watch />
    </section>
  )
}
