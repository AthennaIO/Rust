// The guide as HTML. Its Markdown is also read by GitHub and by rustdoc, which runs the
// examples, so what is only for them is taken out here.
import { createHighlighter } from 'shiki'
import dracula from 'shiki/themes/dracula.mjs'

const LANGUAGES = [
  'rust',
  'dockerfile',
  'html',
  'ini',
  'js',
  'json',
  'jsx',
  'lua',
  'nginx',
  'shell',
  'sql',
  'toml',
  'tsx',
  'text'
]
const KINDS = ['note', 'tip', 'warning', 'caution', 'tldr']

// Dracula, with its colors as variables of the CSS: one HTML has it and its light version.
const COLORS = {
  '#f8f8f2': 'var(--code-fg)',
  '#6272a4': 'var(--code-comment)',
  '#8be9fd': 'var(--code-cyan)',
  '#8be9fe': 'var(--code-cyan)',
  '#50fa7b': 'var(--code-green)',
  '#ffb86c': 'var(--code-orange)',
  '#ff79c6': 'var(--code-pink)',
  '#bd93f9': 'var(--code-purple)',
  '#ff5555': 'var(--code-red)',
  '#f1fa8c': 'var(--code-yellow)',
  '#e9f284': 'var(--code-yellow)'
}

// Without its italics, which are harder to read.
const theme = {
  ...dracula,
  tokenColors: dracula.tokenColors.map(({ settings: { fontStyle: _, ...settings }, ...rule }) => ({
    ...rule,
    settings
  }))
}

const highlighter = await createHighlighter({ themes: [theme], langs: LANGUAGES })

const visit = (node, change) => {
  change(node)
  node.children?.forEach(child => visit(child, change))
}

const textOf = node => node.value ?? node.children?.map(textOf).join('') ?? ''

// The first page of a file starts with its own table of contents, which the page shows in a
// column.
const isContents = node =>
  node.type === 'list' &&
  node.children.every(item => {
    const link = item.children[0]?.children?.[0]

    return link?.type === 'link' && link.url.startsWith('#')
  })

const hideTestLines = code =>
  code
    .split('\n')
    .filter(line => !/^\s*#( |$)/.test(line))
    .map(line => line.replace(/^(\s*)##/, '$1#'))
    .join('\n')
    .trim()

// `> [!NOTE]` or `> **Note**` becomes a card.
const toCallout = quote => {
  const first = quote.children[0]?.children?.[0]
  const match =
    first?.type === 'strong'
      ? [textOf(first), textOf(first)]
      : first?.type === 'text' && first.value.match(/^\[!(\w+)\]\s*/)
  const kind = match && match[1].toLowerCase().replace(';', '')

  if (!KINDS.includes(kind)) return

  if (first.type === 'strong') {
    quote.children[0].children.shift()
  } else {
    first.value = first.value.slice(match[0].length)
  }

  quote.data = { hName: 'aside', hProperties: { kind } }
}

export function remarkGuide() {
  return tree => {
    const title = tree.children.findIndex(node => node.type === 'heading' && node.depth === 1)
    const firstSection = tree.children.findIndex(
      node => node.type === 'heading' && node.depth === 2
    )
    const contents = tree.children.findIndex(isContents)

    if (title >= 0 && contents > title && contents < firstSection) tree.children.splice(contents, 1)

    visit(tree, node => {
      if (node.type === 'blockquote') toCallout(node)

      if (node.type === 'code') {
        node.lang = node.lang?.split(',')[0] || 'text'

        if (node.lang === 'rust') node.value = hideTestLines(node.value)

        if (!LANGUAGES.includes(node.lang)) {
          throw new Error(`Add the language "${node.lang}" to resources/markdown.js`)
        }
      }
    })
  }
}

const slug = text =>
  text
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s_-]/gu, '')
    .replace(/\s/g, '-')

const highlight = node => {
  const code = node.children[0]
  const lang = code.properties.className?.[0]?.replace('language-', '') ?? 'text'
  const root = highlighter.codeToHast(textOf(code).trimEnd(), {
    lang,
    theme: 'dracula',
    colorReplacements: COLORS
  })
  const pre = root.children[0]

  node.properties = { className: pre.properties.class, translate: 'no', lang }
  node.children = pre.children
}

export function rehypeGuide() {
  return tree => {
    const seen = new Map()

    visit(tree, node => {
      if (node.tagName === 'pre') highlight(node)

      if (/^h[1-6]$/.test(node.tagName ?? '')) {
        const id = slug(textOf(node))
        const count = seen.get(id) ?? 0

        seen.set(id, count + 1)
        node.properties.id = count ? `${id}-${count}` : id
      }
    })
  }
}
