#!/usr/bin/env node
// The `htm` command: converts HTML to Markdown (`htm --help`), or runs the MCP server (`htm mcp`).
'use strict'

const { runHtm } = require('./index.js')

process.exitCode = runHtm(['htm', ...process.argv.slice(2)])
