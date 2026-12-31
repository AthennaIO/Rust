import { AlignLeft, Bot, ListTree, Pencil } from 'lucide-react'
import type { ComponentType } from 'react'
import { Glyph } from '../shared/glyph'
import { Icon } from '../shared/icon'
import { REPOSITORY } from '../shared/links'
import { OwlColors } from '../shared/owl'
import { Search } from '../shared/search'
import { Sponsors } from '../shared/sponsors'
import { Place, components } from './content'
import { Header } from './header'
import { GROUPS, iconOf } from './icons'

type Item = { slug: string; title: string; group: string; file: string }
type Page = Item & {
  install: string | null
  headings: { level: number; id: string; text: string }[]
}

export type DocsProps = { page: Page; menu: Item[]; version: string }

type Content = ComponentType<{ components: typeof components }>

// Each page of the guide, compiled by Vite.
const contents = import.meta.glob<Content>(
  ['../../../../crates/*/guide/*.{md,mdx}', '../../../../guide/*.mdx'],
  {
    eager: true,
    import: 'default'
  }
)

// Only the group of the page starts open. With one `name`, opening a group closes the other.
function Menu({ menu, page, name }: { menu: Item[]; page: Page; name: string }) {
  const groups = [...new Set(menu.map(item => item.group))]

  return groups.map(group => (
    <details key={group} name={name} open={group === page.group}>
      <summary>
        <Glyph of={GROUPS[group]} />
        <span>{group}</span>
        <Icon name="chevron" />
      </summary>
      <ul>
        {menu
          .filter(item => item.group === group)
          .map(({ slug, title }) => (
            <li key={slug}>
              <a href={`/docs/${slug}`} aria-current={slug === page.slug ? 'page' : undefined}>
                {title}
              </a>
            </li>
          ))}
      </ul>
    </details>
  ))
}

function Near({ menu, page }: { menu: Item[]; page: Page }) {
  const at = menu.findIndex(item => item.slug === page.slug)
  const previous = menu[at - 1]
  const next = menu[at + 1]

  return (
    <div className="near">
      {previous ? (
        <a className="prev" href={`/docs/${previous.slug}`}>
          <Glyph of={iconOf(previous.slug)} />
          <span>Previous</span>
          <b>{previous.title}</b>
        </a>
      ) : (
        <i />
      )}
      {next ? (
        <a className="next" href={`/docs/${next.slug}`}>
          <Glyph of={iconOf(next.slug)} />
          <span>Next</span>
          <b>{next.title}</b>
        </a>
      ) : (
        <i />
      )}
    </div>
  )
}

/** The page as Markdown, for who works with an agent. */
function Take({ page }: { page: Page }) {
  const markdown = `/docs/${page.slug}.md`

  return (
    <div className="take">
      <h2>
        <Glyph of={Bot} />
        For your agent
      </h2>
      <button type="button" className="copy" data-markdown={markdown}>
        <Icon name="prompt" />
        <span className="lbl">Copy this page</span>
      </button>
      <a href={markdown}>
        <Icon name="open" />
        View as Markdown
      </a>
      <a href="/llms.txt">
        <Glyph of={ListTree} />
        Index of the guide
      </a>
    </div>
  )
}

function Rail({ page }: { page: Page }) {
  return (
    <div className="rail">
      <Sponsors />
      <Take page={page} />
      <nav className="toc" aria-label="On this page">
        <h2>
          <Glyph of={AlignLeft} />
          On this page
        </h2>
        <ul>
          {page.headings
            .filter(({ level }) => level === 2 || level === 3)
            .map(({ level, id, text }) => (
              <li key={id} className={`n${level}`}>
                <a href={`#${id}`}>{text}</a>
              </li>
            ))}
        </ul>
      </nav>
    </div>
  )
}

export function Docs({ page, menu, version }: DocsProps) {
  const Content = contents[`../../../../${page.file}`]

  if (!Content) throw new Error(`Vite did not find ${page.file}`)

  const routes = new Map(menu.map(item => [item.file, item.slug]))

  return (
    <>
      <OwlColors />
      <a className="skip" href="#guide-page">
        Skip to the text
      </a>
      <Header version={version} />
      <details className="phone">
        <summary>Menu of the guide</summary>
        <nav className="side" aria-label="Guide">
          <Menu menu={menu} page={page} name="phone-menu" />
        </nav>
      </details>
      <div className="page">
        <nav className="side" aria-label="Guide">
          <Menu menu={menu} page={page} name="menu" />
        </nav>
        <main id="guide-page">
          <article>
            <div className="where">{page.group}</div>
            <Place value={{ file: page.file, slug: page.slug, install: page.install, routes }}>
              <Content components={components} />
            </Place>
            <div className="low">
              <Take page={page} />
              <Sponsors />
            </div>
            <Near menu={menu} page={page} />
            <a className="edit" href={`${REPOSITORY}/blob/develop/${page.file}`}>
              <Glyph of={Pencil} />
              See this page in the repository
            </a>
          </article>
        </main>
        <Rail page={page} />
      </div>
      <Search />
    </>
  )
}
