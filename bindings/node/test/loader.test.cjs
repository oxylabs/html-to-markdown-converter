// The loader: which native package it looks for, and what it says when that package is missing.
const { test } = require('node:test')
const assert = require('node:assert/strict')
const { execFileSync } = require('node:child_process')
const { copyFileSync, mkdtempSync, readFileSync, writeFileSync } = require('node:fs')
const { tmpdir } = require('node:os')
const { dirname, join } = require('node:path')

// The package as installed: this directory's parent, or node_modules where the packed package is tested.
const PACKAGE = dirname(require.resolve('html-to-markdown-converter'))

/** This system's platform package suffix, as the packages are named. */
function suffix() {
  const { platform, arch } = process
  if (platform === 'win32') return `win32-${arch}-msvc`
  if (platform === 'linux') {
    const glibc = process.report?.getReport()?.header?.glibcVersionRuntime
    return `linux-${arch}-${glibc ? 'gnu' : 'musl'}`
  }
  return `${platform}-${arch}`
}

/** Loads a copy of the loader under the package name `name`, with no native build beside it. */
function loadCopy(name) {
  const dir = mkdtempSync(join(tmpdir(), 'htm-loader-'))
  copyFileSync(join(PACKAGE, 'index.js'), join(dir, 'index.js'))
  writeFileSync(join(dir, 'package.json'), JSON.stringify({ name, version: '0.0.0' }))
  try {
    execFileSync(process.execPath, ['-e', "require('./index.js')"], { cwd: dir, encoding: 'utf8', stdio: 'pipe' })
    return null
  } catch (error) {
    return error.stderr
  }
}

test('a missing native package names the package to install, under the package\'s own name', () => {
  const stderr = loadCopy('@example/converter')
  assert.ok(stderr, 'the copy loaded without a native package')
  assert.match(stderr, new RegExp(`@example/converter-${suffix()}`))
  assert.match(stderr, /--omit=optional/)
  assert.match(stderr, /install @example\/converter again on this machine/)
})

test('the loader knows only the eight systems the package is built for', () => {
  const source = readFileSync(join(PACKAGE, 'index.js'), 'utf8')
  const built = ['linux-x64-gnu', 'linux-arm64-gnu', 'linux-x64-musl', 'linux-arm64-musl', 'darwin-x64', 'darwin-arm64', 'win32-x64-msvc', 'win32-arm64-msvc']
  for (const name of built) assert.ok(source.includes(`'${name}'`), name)
  for (const other of ['freebsd', 'android', 'riscv', 'ppc64', 's390x', 'wasi', 'ia32', 'armv7', 'loong']) {
    assert.ok(!source.includes(other), other)
  }
})
