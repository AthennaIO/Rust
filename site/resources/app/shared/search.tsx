import { Icon } from './icon'
import { Owl } from './owl'

/** The dialog of the search. `resources/browser/search.js` opens it and writes the results. */
export function Search() {
  return (
    <dialog className="find" aria-label="Search the docs">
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
