/**
 * Count how many times each public item is used, and write it as JSON.
 *
 * The TypeScript compiler resolves every reference, so `user.save()` counts for
 * `BaseModel.save` and not for any other method called `save`.
 *
 *   npm run usage framework  out.json     the Athenna packages themselves
 *   npm run usage <folder>   out.json     an application that has `node_modules`
 *
 * Run `npm run generate` once before. The output has no project name, and only the
 * sum of all projects goes to the inventory.
 */

import ts from 'typescript'
import { globSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { LIBRARIES, NODE_ROOT, PACKAGES, createFrameworkProgram, identify, readJson } from './packages.mjs'

const [target, output] = process.argv.slice(2)
const isFramework = target === 'framework'
const names = new Set(readJson(join(import.meta.dirname, 'node_modules/.cache/names.json')))

function createProjectProgram(folder) {
  const config = join(folder, 'tsconfig.json')
  const { options } = ts.parseJsonConfigFileContent(
    ts.readConfigFile(config, path => readFileSync(path, 'utf8')).config,
    ts.sys,
    dirname(config)
  )
  const files = globSync('{src,tests}/**/*.ts', { cwd: folder })
    .filter(path => !path.includes('node_modules') && !path.endsWith('.d.ts'))
    .map(path => join(folder, path))

  return ts.createProgram(files, { ...options, noEmit: true, skipLibCheck: true })
}

const program = isFramework ? createFrameworkProgram(['src', 'tests']) : createProjectProgram(resolve(target))
const checker = program.getTypeChecker()
const counts = {}
const libraries = {}

// Asking the compiler about every identifier is slow, so first gather the names
// that the libraries declare.
for (const file of isFramework ? [] : program.getSourceFiles()) {
  const library = file.fileName.match(/.*node_modules\/((?:@[^/]+\/)?[^/]+)\//)?.[1]

  if (library in LIBRARIES) {
    const collect = node => {
      if ((ts.isClassElement(node) || ts.isTypeElement(node)) && node.name && ts.isIdentifier(node.name)) {
        names.add(node.name.text)
      }

      ts.forEachChild(node, collect)
    }

    collect(file)
  }
}

let files = 0

for (const file of program.getSourceFiles()) {
  if (file.isDeclarationFile || file.fileName.includes('node_modules')) {
    continue
  }

  const owner = Object.entries(PACKAGES).find(([, directory]) =>
    file.fileName.startsWith(`${join(NODE_ROOT, directory)}/`)
  )?.[0]

  files++

  const visit = node => {
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) {
      return
    }

    if (ts.isIdentifier(node) && names.has(node.text)) {
      let symbol = checker.getSymbolAtLocation(node)

      if (symbol && symbol.flags & ts.SymbolFlags.Alias) {
        symbol = checker.getAliasedSymbol(symbol)
      }

      const found = new Set()

      for (const declaration of symbol?.declarations ?? []) {
        const id = identify(declaration)

        if (id?.library) {
          const key = `${id.pkg}:${id.library}:${id.item}`

          libraries[key] = (libraries[key] ?? 0) + 1
          break
        }

        if (id && !(isFramework && id.pkg === owner)) {
          found.add(`${id.pkg}:${id.item}`)
        }
      }

      found.forEach(key => (counts[key] = (counts[key] ?? 0) + 1))
    }

    ts.forEachChild(node, visit)
  }

  visit(file)
}

writeFileSync(output, JSON.stringify({ kind: isFramework ? 'framework' : 'projects', counts, libraries }))
console.log(`${files} files, ${Object.keys(counts).length} items in use, ${Object.keys(libraries).length} from libraries`)
