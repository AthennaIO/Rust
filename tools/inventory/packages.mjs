/**
 * Where the Node.js packages live and how to read them. The other scripts
 * use it, so both look at the exact same source.
 */

import ts from 'typescript'
import { existsSync, globSync, readFileSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const here = dirname(fileURLToPath(import.meta.url))

export const RUST_ROOT = resolve(here, '../..')

/** Folder that has one directory per Node.js package. */
export const NODE_ROOT = resolve(process.env.ATHENNA_NODE ?? join(RUST_ROOT, '..'))

/** Rust crate name -> directory of the Node.js package it comes from. */
export const PACKAGES = {
  common: 'Common',
  config: 'Config',
  ioc: 'IoC',
  test: 'Test',
  logger: 'Logger',
  storage: 'Storage',
  cache: 'Cache',
  throttle: 'RateLimiter',
  validator: 'Validator',
  view: 'View',
  artisan: 'Artisan',
  http: 'Http',
  core: 'Core',
  database: 'Database',
  queue: 'Queue',
  event: 'Event',
  cron: 'Cron',
  otel: 'Otel',
  mcp: 'Mcp',
  vite: 'Vite',
  mail: 'Mail',
  resource: 'Resource',
  sentry: 'Sentry',
  cli: 'Cli'
}

/**
 * Libraries whose API reaches the applications through a package. `v.string()` is
 * written by VineJS, but for who uses Athenna it is part of the validator.
 */
export const LIBRARIES = {
  '@vinejs/vine': 'validator',
  '@japa/assert': 'test',
  '@japa/runner': 'test',
  '@types/sinon': 'test',
  'collect.js': 'common',
  got: 'common',
  knex: 'database',
  mongoose: 'database',
  fastify: 'http',
  'edge.js': 'view',
  commander: 'artisan',
  nodemailer: 'mail'
}

export function readJson(path) {
  return JSON.parse(readFileSync(path, 'utf8'))
}

/** Every `.ts` file of a package folder, such as `src` or `tests`. */
export function sources(name, folder) {
  return globSync(`${folder}/**/*.ts`, { cwd: join(NODE_ROOT, PACKAGES[name]) })
    .filter(path => !path.includes('node_modules') && !path.endsWith('.d.ts'))
    .map(path => join(NODE_ROOT, PACKAGES[name], path))
    .sort()
}

/** One program with every package, where `@athenna/x` resolves to its source. */
export function createFrameworkProgram(folders) {
  const paths = {}

  for (const directory of Object.values(PACKAGES)) {
    const { name, exports = {} } = readJson(join(NODE_ROOT, directory, 'package.json'))

    for (const [key, target] of Object.entries(exports)) {
      const file = join(NODE_ROOT, directory, String(target).replace(/\.js$/, '.ts'))

      if (existsSync(file) && file.endsWith('.ts')) {
        paths[join(name, key)] = [file]
      }
    }
  }

  const files = Object.keys(PACKAGES).flatMap(name => folders.flatMap(folder => sources(name, folder)))

  return ts.createProgram(files, {
    paths,
    noEmit: true,
    allowJs: false,
    skipLibCheck: true,
    experimentalDecorators: true,
    target: ts.ScriptTarget.ESNext,
    module: ts.ModuleKind.NodeNext,
    moduleResolution: ts.ModuleResolutionKind.NodeNext
  })
}

/**
 * Identify a declaration as `package` + `Class.member`, whether it comes from
 * the source or from the `.d.ts` files published on npm.
 */
export function identify(declaration) {
  const file = declaration.getSourceFile().fileName
  const published = file.match(/node_modules\/@athenna\/([a-z]+)\/(?!node_modules)/)
  const local = Object.entries(PACKAGES).find(([, directory]) => {
    const path = relative(join(NODE_ROOT, directory), file)

    return path.startsWith('src/')
  })
  const pkg = published?.[1] ?? local?.[0]

  if (!pkg || !(pkg in PACKAGES)) {
    return identifyLibrary(declaration, file)
  }

  const name = declaration.name && ts.isIdentifier(declaration.name) ? declaration.name.text : null
  const parent = declaration.parent

  if (!name) {
    return null
  }

  if (parent && (ts.isClassLike(parent) || ts.isInterfaceDeclaration(parent))) {
    // Members of the global interfaces belong to the class that implements them.
    const owner = parent.name?.text

    return owner ? { pkg, item: `${owner}.${name}` } : null
  }

  const topLevel =
    ts.isClassLike(declaration) ||
    ts.isInterfaceDeclaration(declaration) ||
    ts.isTypeAliasDeclaration(declaration) ||
    ts.isEnumDeclaration(declaration) ||
    ts.isFunctionDeclaration(declaration) ||
    ts.isVariableDeclaration(declaration)

  return topLevel ? { pkg, item: name } : null
}

function identifyLibrary(declaration, file) {
  const library = file.match(/.*node_modules\/((?:@[^/]+\/)?[^/]+)\//)?.[1]
  const pkg = LIBRARIES[library]
  const owner = declaration.parent?.name?.text
  const name = declaration.name && ts.isIdentifier(declaration.name) ? declaration.name.text : null
  const isMember =
    declaration.parent && (ts.isClassLike(declaration.parent) || ts.isInterfaceDeclaration(declaration.parent))

  return pkg && name && owner && isMember ? { pkg, library, item: `${owner}.${name}` } : null
}
