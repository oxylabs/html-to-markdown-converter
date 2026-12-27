// Puts the license files, NOTICE and the third-party notices into the platform packages, and
// lists them in each package's `files`. The platform packages hold the native addon, which
// contains the third-party code, so they need these files; `napi create-npm-dirs` does not add
// them. Run it after `napi create-npm-dirs` and `napi artifacts`, before publishing:
//
//     node ci/add_licences.mjs
import { copyFileSync, existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const PACKAGE = join(dirname(fileURLToPath(import.meta.url)), '..')

/** The files every platform package carries, copied from the main package's directory. */
export const LICENCES = ['LICENSE-MIT', 'LICENSE-APACHE', 'NOTICE', 'THIRD-PARTY-NOTICES.md']

/** Copies the files into the platform package in `dir` and adds them to its `files`. */
export function addLicences(dir) {
  const path = join(dir, 'package.json')
  const manifest = JSON.parse(readFileSync(path, 'utf8'))
  const files = manifest.files ?? []
  manifest.files = [...files, ...LICENCES.filter((name) => !files.includes(name))]
  writeFileSync(path, JSON.stringify(manifest, null, 2) + '\n')
  for (const name of LICENCES) copyFileSync(join(PACKAGE, name), join(dir, name))
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const npm = join(PACKAGE, 'npm')
  const dirs = existsSync(npm)
    ? readdirSync(npm, { withFileTypes: true })
        .filter((entry) => entry.isDirectory() && existsSync(join(npm, entry.name, 'package.json')))
        .map((entry) => join(npm, entry.name))
    : []
  if (dirs.length === 0) {
    console.error('add_licences: no platform packages in npm/: run npx napi create-npm-dirs first')
    process.exit(1)
  }
  for (const dir of dirs) addLicences(dir)
  console.log(`add_licences: ${LICENCES.join(', ')} added to ${dirs.length} platform packages`)
}
