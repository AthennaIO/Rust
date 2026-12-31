import { Moon, Sun } from 'lucide-react'
import { GitHub, Glyph } from '../shared/glyph'
import { Icon } from '../shared/icon'
import { NODE_DOCS, REPOSITORY } from '../shared/links'
import { Owl } from '../shared/owl'

function Versions({ version }: { version: string }) {
  return (
    <div className="ver">
      <button
        type="button"
        aria-haspopup="true"
        aria-expanded="false"
        aria-controls="versions"
        aria-label={`Version ${version}. Change version`}
      >
        {version}
        <Icon name="chevron" />
      </button>
      <ul id="versions" hidden>
        <li>
          <a href="#guide-page" aria-current="true">
            <b>{version}</b>
            <span>Rust, in development</span>
          </a>
        </li>
        <li>
          <a href={NODE_DOCS}>
            <b>5.x</b>
            <span>Node.js, at athenna.io</span>
          </a>
        </li>
      </ul>
    </div>
  )
}

/** Without a version, as in the page of an address that does not exist, there is no menu. */
export function Header({ version }: { version?: string }) {
  return (
    <header className="nav">
      <a className="brand" href="/">
        <Owl />
        Athenna
      </a>
      {version && <Versions version={version} />}
      <span className="space" />
      <button type="button" className="field" data-find="" aria-label="Search the docs">
        <Icon name="search" />
        <span>Search the docs</span>
        <kbd className="wide k">⌘K</kbd>
      </button>
      <span className="space" />
      <button type="button" className="wide turn-theme">
        <span className="sky">
          <Glyph of={Moon} />
          <Glyph of={Sun} />
        </span>
        <span className="name">Dark</span>
      </button>
      <a className="wide" href={REPOSITORY}>
        <GitHub />
        GitHub
      </a>
    </header>
  )
}
