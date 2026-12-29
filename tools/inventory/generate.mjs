/**
 * Write `inventory/<package>.md`: every public item and every test of a Node.js
 * package, each one with a status.
 *
 * It is safe to run again. Statuses and notes already written are kept, new
 * items enter as `pending`, and items that no longer exist are removed. Without usage
 * files, the counts already written are kept too.
 *
 *   npm run generate [usage.json ...]
 */

import ts from 'typescript'
import { execSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { NODE_ROOT, PACKAGES, RUST_ROOT, createFrameworkProgram, readJson, sources } from './packages.mjs'

const program = createFrameworkProgram(['src', 'tests'])
const checker = program.getTypeChecker()

function isHidden(member) {
  const flags = ts.getCombinedModifierFlags(member)

  return Boolean(flags & (ts.ModifierFlags.Private | ts.ModifierFlags.Protected))
}

function classItems(declaration, name) {
  const items = [{ item: name, kind: 'class' }]

  for (const member of declaration.members) {
    if (!member.name || !ts.isIdentifier(member.name) || isHidden(member)) {
      continue
    }

    const isStatic = Boolean(ts.getCombinedModifierFlags(member) & ts.ModifierFlags.Static)
    const isMethod = ts.isMethodDeclaration(member)

    items.push({
      item: `${name}.${member.name.text}`,
      kind: `${isStatic ? 'static ' : ''}${isMethod ? 'method' : 'property'}`
    })
  }

  return items
}

function symbolItems(symbol) {
  const target = symbol.flags & ts.SymbolFlags.Alias ? checker.getAliasedSymbol(symbol) : symbol
  const declaration = target.valueDeclaration ?? target.declarations?.[0]

  if (!declaration || declaration.getSourceFile().fileName.includes('node_modules')) {
    return []
  }

  if (ts.isClassLike(declaration)) return classItems(declaration, symbol.name)
  if (ts.isEnumDeclaration(declaration)) return [{ item: symbol.name, kind: 'enum' }]
  if (ts.isFunctionDeclaration(declaration)) return [{ item: symbol.name, kind: 'function' }]
  if (ts.isVariableDeclaration(declaration)) return [{ item: symbol.name, kind: 'constant' }]

  return [{ item: symbol.name, kind: 'type' }]
}

/**
 * Things a package adds to the global scope, such as `Array.prototype.random`, or to
 * another library, such as `assert.calledOnce()` in the `Assert` of japa.
 */
function globalItems(file) {
  const items = []

  ts.forEachChild(file, node => {
    const isGlobal = ts.isModuleDeclaration(node) && node.name.text === 'global'
    const isExtension = ts.isModuleDeclaration(node) && ts.isStringLiteral(node.name)

    if ((!isGlobal && !isExtension) || !node.body || !ts.isModuleBlock(node.body)) {
      return
    }

    const kind = isGlobal ? 'global' : 'extension'

    for (const statement of node.body.statements) {
      if (ts.isInterfaceDeclaration(statement)) {
        for (const member of statement.members) {
          if (member.name) {
            items.push({ item: `${statement.name.text}.${member.name.getText()}`, kind })
          }
        }
      } else if (ts.isVariableStatement(statement)) {
        for (const { name } of statement.declarationList.declarations) {
          items.push({ item: name.getText(), kind })
        }
      } else if (statement.name) {
        items.push({ item: statement.name.text, kind })
      }
    }
  })

  return items
}

function publicItems(name) {
  const directory = join(NODE_ROOT, PACKAGES[name])
  const { exports = {} } = readJson(join(directory, 'package.json'))
  const entries = Object.values(exports)
    .map(target => join(directory, String(target).replace(/\.js$/, '.ts')))
    .filter(path => path.endsWith('.ts') && existsSync(path))

  // A package without exports is an application: everything it has is listed.
  const files = entries.length ? entries : sources(name, 'src')
  const items = new Map()

  for (const path of files) {
    const module = checker.getSymbolAtLocation(program.getSourceFile(path))

    for (const symbol of module ? checker.getExportsOfModule(module) : []) {
      const found = symbolItems(symbol)
      // A default export has no name of its own.
      const label = symbol.name === 'default' ? path.split('/').pop().replace('.ts', '') : null

      for (const entry of found) {
        const item = label ? entry.item.replace(/^default/, label) : entry.item

        items.set(item, items.get(item) ?? { ...entry, item })
      }
    }
  }

  for (const path of sources(name, 'src')) {
    for (const entry of globalItems(program.getSourceFile(path))) {
      items.set(entry.item, entry)
    }
  }

  // Some classes are never exported but applications still use them, because a
  // public method returns them: `Route.group()` returns a `RouteGroup`.
  const isListed = declaration => items.has(declaration.name?.text)
  const classes = sources(name, 'src').flatMap(path => {
    return program.getSourceFile(path).statements.filter(node => ts.isClassDeclaration(node) && node.name)
  })

  for (let found = true; found; ) {
    found = false

    for (const declaration of classes.filter(isListed)) {
      for (const returned of returnedClasses(declaration)) {
        if (classes.includes(returned) && !isListed(returned)) {
          classItems(returned, returned.name.text).forEach(entry => items.set(entry.item, entry))
          found = true
        }
      }
    }
  }

  // What is left are drivers, exceptions and helpers. Applications never call them
  // directly, but what they do must exist in Rust too.
  for (const declaration of classes.filter(node => !isListed(node))) {
    items.set(declaration.name.text, { item: declaration.name.text, kind: 'internal class' })
  }

  return [...items.values()]
}

/** The classes that the public members of a class give back to who calls them. */
function returnedClasses(declaration) {
  const found = new Set()
  const add = (type, depth = 0) => {
    const node = type.symbol?.valueDeclaration

    if (node && ts.isClassLike(node)) {
      found.add(node)
    }

    if (depth < 3) {
      const inner = type.isUnionOrIntersection() ? type.types : (checker.getTypeArguments(type) ?? [])

      inner.forEach(child => add(child, depth + 1))
    }
  }

  for (const member of declaration.members) {
    if (!member.name || isHidden(member)) {
      continue
    }

    const type = checker.getTypeAtLocation(member)
    const signatures = type.getCallSignatures()

    if (signatures.length) {
      signatures.forEach(signature => add(signature.getReturnType()))
    } else {
      add(type)
    }
  }

  return found
}

function testItems(name) {
  const root = join(NODE_ROOT, PACKAGES[name], 'tests')
  const items = []

  for (const path of sources(name, 'tests')) {
    const visit = node => {
      const decorators = ts.canHaveDecorators(node) ? (ts.getDecorators(node) ?? []) : []

      if (ts.isMethodDeclaration(node) && decorators.some(d => /^@Test\b(?!Case)/.test(d.getText()))) {
        items.push({ item: `${relative(root, path).replace('.ts', '')} > ${node.name.getText()}` })
      }

      ts.forEachChild(node, visit)
    }

    visit(program.getSourceFile(path))
  }

  return items
}

/** Read the statuses and notes of a file written before. */
function readDecisions(path) {
  const decisions = new Map()

  if (!existsSync(path)) {
    return { stage: 'not started', decisions }
  }

  const text = readFileSync(path, 'utf8')

  for (const line of text.split('\n')) {
    const cells = line.split(/(?<!\\)\|/).map(cell => cell.trim())
    const item = cells[2]?.match(/^`(.+)`$/)?.[1]

    if (item) {
      const [projects, framework] = cells.filter(cell => /^\d+$/.test(cell))

      const library = item.includes(': ') ? cells[3] : null

      decisions.set(item, { status: cells[1], notes: cells.at(-2), projects, framework, library })
    }
  }

  return { stage: text.match(/^- Stage: (.+)$/m)?.[1] ?? 'not started', decisions }
}

/** What the applications use from the libraries behind a package, most used first. */
function libraryItems(name, decisions) {
  if (!hasUsage) {
    return [...decisions]
      .filter(([, { library }]) => library)
      .map(([item, { library, projects }]) => ({ item, library, projects }))
  }

  return Object.entries(usage.libraries)
    .map(([key, projects]) => {
      const [pkg, library, item] = key.split(':')

      return { pkg, library, item: `${library}: ${item}`, projects }
    })
    .filter(({ pkg }) => pkg === name)
    .sort((a, b) => b.projects - a.projects || a.item.localeCompare(b.item))
}

function git(directory, command) {
  return execSync(`git -C ${JSON.stringify(directory)} ${command}`).toString().trim()
}

const usage = { projects: {}, framework: {}, libraries: {} }

for (const path of process.argv.slice(2)) {
  const { kind, counts, libraries } = readJson(path)

  for (const [key, count] of Object.entries(counts)) {
    usage[kind][key] = (usage[kind][key] ?? 0) + count
  }

  // Athenna itself is the one wrapping the libraries, so only applications count.
  for (const [key, count] of Object.entries(kind === 'projects' ? libraries : {})) {
    usage.libraries[key] = (usage.libraries[key] ?? 0) + count
  }
}

const hasUsage = process.argv.length > 2
const names = new Set()

mkdirSync(join(RUST_ROOT, 'inventory'), { recursive: true })

for (const name of Object.keys(PACKAGES)) {
  const directory = join(NODE_ROOT, PACKAGES[name])
  const file = join(RUST_ROOT, 'inventory', `${name}.md`)
  const { name: npmName, version } = readJson(join(directory, 'package.json'))
  const { stage, decisions } = readDecisions(file)
  const items = publicItems(name)
  const tests = testItems(name)
  const isDirty = git(directory, 'status --porcelain -- src tests') !== ''
  const status = item => decisions.get(item) ?? { status: 'pending', notes: '' }
  const count = (kind, item) => {
    return hasUsage ? (usage[kind][`${name}:${item}`] ?? 0) : (decisions.get(item)?.[kind] ?? '?')
  }
  const libraries = libraryItems(name, decisions)

  items.forEach(({ item }) => names.add(item.split('.').pop()))

  const lines = [
    `# ${name}`,
    '',
    '<!-- Written by tools/inventory. Edit only `Stage`, `Status` and `Notes`. -->',
    '',
    `- Source: \`${npmName}@${version}\`, commit \`${git(directory, 'rev-parse --short HEAD')}\`${isDirty ? ' with local changes' : ''}`,
    `- Stage: ${stage}`,
    `- Public items: ${items.length}`,
    `- Items from other libraries: ${libraries.length}`,
    `- Tests: ${tests.length}`,
    '',
    '## Public items',
    '',
    '`Projects` counts the uses in our applications. `Framework` counts the uses in the',
    'other Athenna packages. Both include tests.',
    '',
    '| Status | Item | Kind | Projects | Framework | Notes |',
    '| --- | --- | --- | ---: | ---: | --- |',
    ...items.map(({ item, kind }) => {
      const { status: value, notes } = status(item)

      return `| ${value} | \`${item}\` | ${kind} | ${count('projects', item)} | ${count('framework', item)} | ${notes} |`
    }),
    ''
  ]

  if (libraries.length) {
    lines.push(
      '## From other libraries',
      '',
      'Our applications reach these through this package, although another library wrote',
      'them. Only the ones in use are listed.',
      '',
      '| Status | Item | Library | Projects | Notes |',
      '| --- | --- | --- | ---: | --- |',
      ...libraries.map(({ item, library, projects }) => {
        return `| ${status(item).status} | \`${item}\` | ${library} | ${projects} | ${status(item).notes} |`
      }),
      ''
    )
  }

  lines.push('## Tests', '')

  if (tests.length) {
    lines.push('| Status | Test | Notes |', '| --- | --- | --- |')
    lines.push(...tests.map(({ item }) => `| ${status(item).status} | \`${item}\` | ${status(item).notes} |`))
  } else {
    lines.push('This package has no tests in Node.js.')
  }

  writeFileSync(file, `${lines.join('\n')}\n`)
  console.log(name.padEnd(12), 'items', String(items.length).padStart(5), ' tests', String(tests.length).padStart(5))
}

// `usage.mjs` only looks at identifiers with one of these names.
mkdirSync(join(import.meta.dirname, 'node_modules/.cache'), { recursive: true })
writeFileSync(join(import.meta.dirname, 'node_modules/.cache/names.json'), JSON.stringify([...names]))
