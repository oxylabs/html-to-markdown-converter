// What the tests share: the repository's fixture cases, read as the other languages read them.
import { readdirSync, readFileSync, existsSync } from 'node:fs'
import { join, dirname } from 'node:path'
import { fileURLToPath } from 'node:url'

import { createRequire } from 'node:module'

/** The repository, for its fixtures: `HTM_REPOSITORY`, else the checkout these tests are in. */
export const ROOT = process.env.HTM_REPOSITORY ?? join(dirname(fileURLToPath(import.meta.url)), '..', '..', '..')

/** The directory of the package under test: this checkout, or an installed copy. */
export const PACKAGE = dirname(createRequire(import.meta.url).resolve('html-to-markdown-converter/package.json'))
const CASES = join(ROOT, 'fixtures', 'cases')

/** A canonical option name in its JavaScript spelling: `max_tokens` becomes `maxTokens`. */
export const camel = (name) => name.replace(/_([a-z])/g, (_, letter) => letter.toUpperCase())

/** Every fixture case in every mode, in a fixed order. */
export function cases() {
  const all = []
  // Only directories hold cases: files the system leaves there (`.DS_Store`) are skipped.
  const dirs = (dir) => readdirSync(dir, { withFileTypes: true }).filter((e) => e.isDirectory()).map((e) => e.name).sort()
  for (const group of dirs(CASES)) {
    const groupDir = join(CASES, group)
    for (const id of dirs(groupDir)) {
      const dir = join(groupDir, id)
      if (!existsSync(join(dir, 'case.json'))) continue
      const kase = JSON.parse(readFileSync(join(dir, 'case.json'), 'utf8'))
      const data = readFileSync(join(dir, kase.input))
      const html = kase.input_kind === 'bytes' ? new Uint8Array(data) : data.toString('utf8')
      for (const mode of kase.modes) {
        const options = { mode }
        for (const [name, value] of Object.entries(kase.options)) options[camel(name)] = value
        all.push({ name: `${group}/${kase.id}/${mode}`, dir, html, options, expect: kase.expect[mode] })
      }
    }
  }
  return all
}

/** Objects match on the expected fields only; lists item by item, with the same length. */
export function subset(expected, actual, where = 'result') {
  if (Array.isArray(expected)) {
    if (!Array.isArray(actual) || actual.length !== expected.length) {
      throw new Error(`${where}: expected ${expected.length} items, got ${JSON.stringify(actual)}`)
    }
    expected.forEach((want, index) => subset(want, actual[index], `${where}[${index}]`))
  } else if (expected !== null && typeof expected === 'object') {
    if (actual === null || typeof actual !== 'object') throw new Error(`${where}: not an object`)
    for (const [key, value] of Object.entries(expected)) {
      if (!(key in actual)) throw new Error(`${where}.${key} is missing`)
      subset(value, actual[key], `${where}.${key}`)
    }
  } else if (expected !== actual) {
    throw new Error(`${where}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`)
  }
}
