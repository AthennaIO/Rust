import { PAGES } from '../docs/icons'
import { Icon } from './icon'
import { Owl } from './owl'

/** The icon of each page, once, for the results that `search.js` writes. */
function Shapes() {
  return (
    <svg style={{ display: 'none' }}>
      {Object.entries(PAGES).map(([slug, Shape]) => (
        <symbol key={slug} id={`page-${slug}`} viewBox="0 0 24 24">
          <Shape />
        </symbol>
      ))}
    </svg>
  )
}

/** The dialog of the search. `resources/browser/search.js` opens it and writes the results. */
export function Search() {
  return (
    <dialog className="find" aria-label="Search the docs">
      <Shapes />
      <div className="desk">
        <div className="perch">
          <Owl />
        </div>
        <form method="dialog">
          <label>
            <Icon name="search" />
            <input
              type="text"
              enterKeyHint="search"
              placeholder="Search the docs"
              aria-label="Search the docs"
              autoComplete="off"
              spellCheck="false"
            />
          </label>
          <ul />
          <div className="keys" aria-hidden="true">
            <span>
              <kbd>↑↓</kbd>Move
            </span>
            <span>
              <kbd>↵</kbd>Open
            </span>
            <span>
              <kbd>esc</kbd>Close
            </span>
          </div>
        </form>
      </div>
    </dialog>
  )
}
