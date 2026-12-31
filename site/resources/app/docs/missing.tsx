import { START } from '../shared/links'
import { Owl, OwlColors } from '../shared/owl'
import { Search } from '../shared/search'
import { Header } from './header'

export function Missing() {
  return (
    <>
      <OwlColors />
      <Header />
      <main className="missing">
        <h1>There is no page here</h1>
        <p>The address may be old, or it may have a typo. Search for what you want to read.</p>
        <div className="give">
          <button type="button" className="field" data-find="">
            Search the docs
          </button>
          <a href={START}>Read the docs</a>
        </div>
        <div className="nest">
          <Owl />
        </div>
      </main>
      <Search />
    </>
  )
}
