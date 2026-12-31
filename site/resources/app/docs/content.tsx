// How the Markdown of the guide becomes the page.
import { FileCode } from 'lucide-react'
import { createContext, useContext, type ComponentProps, type ReactNode } from 'react'
import { Glyph } from '../shared/glyph'
import { Icon } from '../shared/icon'
import { REPOSITORY } from '../shared/links'
import { Owl } from '../shared/owl'
import { LANGUAGES, iconOf } from './icons'

/** The file of the page, and the address of the page of each file. */
export const Place = createContext({
  file: '',
  slug: '',
  install: null as string | null,
  routes: new Map<string, string>()
})

function Link({ href = '', ...props }: ComponentProps<'a'>) {
  const { file, routes } = useContext(Place)

  if (/^(https?:|mailto:|#|\/)/.test(href)) return <a href={href} {...props} />

  const [path, anchor] = href.split('#')
  const target = new URL(path, `file:///${file}`).pathname.slice(1)
  const route = routes.get(target)
  const end = anchor ? `#${anchor}` : ''

  return (
    <a
      href={route ? `/docs/${route}${end}` : `${REPOSITORY}/blob/develop/${target}${end}`}
      {...props}
    />
  )
}

function heading(Tag: 'h2' | 'h3' | 'h4') {
  return function Heading({ id, children }: { id?: string; children?: ReactNode }) {
    return (
      <Tag id={id}>
        {children}
        <a className="anchor" href={`#${id}`} aria-label="Link to this section">
          #
        </a>
      </Tag>
    )
  }
}

/** The title of the page, and the command that adds what it needs. */
function Title({ id, children }: { id?: string; children?: ReactNode }) {
  const { install, slug } = useContext(Place)

  return (
    <>
      <h1 id={id}>
        <span className="tile">
          <Glyph of={iconOf(slug)} />
        </span>
        {children}
      </h1>
      {install && (
        <figure className="code install">
          <pre>{install}</pre>
          <button type="button" className="copy">
            <Icon name="prompt" />
            <span className="lbl">Copy</span>
          </button>
        </figure>
      )}
    </>
  )
}

export function Code({ lang, ...props }: ComponentProps<'pre'>) {
  return (
    <figure className="code">
      <figcaption>
        <span>
          <Glyph of={LANGUAGES[lang ?? ''] ?? FileCode} />
          {lang}
        </span>
        <button type="button" className="copy">
          <Icon name="prompt" />
          <span className="lbl">Copy</span>
        </button>
      </figcaption>
      <pre {...props} />
    </figure>
  )
}

/**
 * The summary of the page. The text is in the HTML and opens without JavaScript; `docs.js`
 * makes the owl read before it.
 */
function Summary({ children }: { children?: ReactNode }) {
  return (
    <details className="tldr">
      <summary>
        <Owl />
        <span>
          <b>TL;DR</b>
          <span className="lbl">No time to read? Click here.</span>
        </span>
        <Icon name="chevron" />
      </summary>
      <div className="short">{children}</div>
    </details>
  )
}

function Callout({ kind = 'note', children }: { kind?: string; children?: ReactNode }) {
  if (kind === 'tldr') return <Summary>{children}</Summary>

  return (
    <aside className={`tell ${kind}`}>
      <div className="up">
        <Owl />
      </div>
      <b className="kind">
        <Icon name={kind} />
        {kind[0].toUpperCase() + kind.slice(1)}
      </b>
      <div>{children}</div>
    </aside>
  )
}

function ForAgents() {
  const { slug } = useContext(Place)

  return (
    <aside className="agent">
      <div className="up">
        <Owl />
      </div>
      <b className="kind">For agents</b>
      <p>
        Working with Claude Code, Codex or Cursor? Give your agent this page, and it follows the
        same conventions as you.
      </p>
      <div className="give">
        <button type="button" className="copy" data-markdown={`/docs/${slug}.md`}>
          <Icon name="prompt" />
          <span className="lbl">Copy this page</span>
        </button>
        <a href="/llms.txt">
          See the index of the guide
          <Icon name="arrow" />
        </a>
      </div>
    </aside>
  )
}

export const components = {
  a: Link,
  aside: Callout,
  h1: Title,
  h2: heading('h2'),
  h3: heading('h3'),
  h4: heading('h4'),
  pre: Code,
  section: ForAgents,
  table: (props: ComponentProps<'table'>) => (
    <div className="table" tabIndex={0}>
      <table {...props} />
    </div>
  )
}
