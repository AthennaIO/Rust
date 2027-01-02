// What was measured, by `benchmarks/run.mjs`. Nothing here is written by hand: the file of the
// results is the one that the script writes, so a number changes only with a new measure.
import { BrainCircuit, ScanText, Timer } from 'lucide-react'
import type { CSSProperties, ReactNode } from 'react'
import results from '../../../../benchmarks/results.json'
import { Glyph } from '../shared/glyph'
import { Server } from './server'

const { agent } = results

function Card({
  icon,
  title,
  text,
  className = '',
  children
}: {
  icon: typeof Timer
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

export type NumbersProps = {
  pages: number
  examples: number
  /** The size of `llms.txt`, and of a page as Markdown on average, in KB. */
  index: number
  page: number
}

export function Numbers({ pages, examples, index, page }: NumbersProps) {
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
            text="From a change in a route to the answer of the compiler, with the line and how to fix it. It is the build of development."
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
        <Server />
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
