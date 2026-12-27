// Checks the packages as users get them: packs the root package and this system's platform
// package, checks what each contains, installs both into a new directory and runs the tests
// there. Run `npm run build` first.
import { execFileSync } from 'node:child_process'
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { addLicences, LICENCES } from './add_licences.mjs'

const PACKAGE = join(dirname(fileURLToPath(import.meta.url)), '..')
const REPOSITORY = join(PACKAGE, '..', '..')
const ROOT_FILES = ['LICENSE-APACHE', 'LICENSE-MIT', 'NOTICE', 'README.md', 'cli.js', 'index.d.ts', 'index.js', 'index.mjs', 'package.json']

/** The platform package's directory name for this system, as napi-rs names it. */
function platform() {
  const { platform: os, arch } = process
  if (os === 'win32') return `win32-${arch}-msvc`
  if (os === 'linux') {
    const glibc = process.report?.getReport()?.header?.glibcVersionRuntime
    return `linux-${arch}-${glibc ? 'gnu' : 'musl'}`
  }
  return `${os}-${arch}`
}

/** Runs npm (a batch file on Windows, which needs a shell). */
function npm(args, cwd) {
  const windows = process.platform === 'win32'
  return execFileSync(windows ? 'npm.cmd' : 'npm', args, { cwd, encoding: 'utf8', shell: windows, stdio: ['ignore', 'pipe', 'inherit'] })
}

function fail(message) {
  console.error(`check_packages: ${message}`)
  process.exit(1)
}

/** Packs `dir` into `destination`; returns the tarball's path, and checks its files. */
function pack(dir, destination, expected) {
  const [result] = JSON.parse(npm(['pack', '--json', '--pack-destination', destination], dir))
  const files = result.files.map((file) => file.path).sort()
  if (JSON.stringify(files) !== JSON.stringify([...expected].sort())) {
    fail(`${result.name} contains ${files.join(', ')}; expected ${[...expected].sort().join(', ')}`)
  }
  console.log(`${result.filename}: ${files.length} files, ${(result.size / 1024).toFixed(0)} KiB packed, ${(result.unpackedSize / 1024).toFixed(0)} KiB unpacked`)
  return join(destination, result.filename)
}

const name = platform()
const binary = `html-to-markdown-converter.${name}.node`
const platformDir = join(PACKAGE, 'npm', name)
if (!existsSync(join(PACKAGE, binary))) fail(`${binary} is missing: run npm run build`)
if (!existsSync(join(platformDir, 'package.json'))) fail(`npm/${name} is missing: run napi create-npm-dirs`)

// The platform package gets the addon, then the licenses, NOTICE and the third-party notices
// (the addon contains that code) from the script the release runs.
copyFileSync(join(PACKAGE, binary), join(platformDir, binary))
addLicences(platformDir)

const work = mkdtempSync(join(tmpdir(), 'htm-packages-'))
const packs = join(work, 'packs')
mkdirSync(packs)
const tarballs = [
  pack(PACKAGE, packs, ROOT_FILES),
  pack(platformDir, packs, [binary, 'README.md', 'package.json', ...LICENCES]),
]

// A new project that installs only the tarballs, with the tests copied in.
const project = join(work, 'project')
mkdirSync(project)
writeFileSync(join(project, 'package.json'), JSON.stringify({ name: 'check', private: true }) + '\n')
npm(['install', '--ignore-scripts', '--no-audit', '--no-fund', '--prefer-offline', ...tarballs], project)
cpSync(join(PACKAGE, 'test'), join(project, 'test'), { recursive: true })
execFileSync(process.execPath, ['--test'], { cwd: project, stdio: 'inherit', env: { ...process.env, HTM_REPOSITORY: REPOSITORY } })
console.log(`the installed packages pass the tests (${work})`)
