// Runs exports of one module on JSON cases from standard input, one per line.
// Arguments: the source file, and the file to write answers to.
import { closeSync, existsSync, openSync, readFileSync, realpathSync, writeSync } from 'node:fs'
import { registerHooks } from 'node:module'
import { fileURLToPath, pathToFileURL } from 'node:url'

const [source, out] = process.argv.slice(-2)
const loaded = new Set()

registerHooks({
  resolve(specifier, context, next) {
    try {
      return next(specifier, context)
    } catch (error) {
      // TypeScript's own compiler accepts `./name` and `./name.js` for `./name.ts`.
      if (!/^\.{1,2}\//.test(specifier) || !context.parentURL) throw error
      for (const to of [`${specifier}.ts`, specifier.replace(/\.js$/, '.ts'), `${specifier}/index.ts`]) {
        const url = new URL(to, context.parentURL)
        if (to !== specifier && existsSync(url)) return next(url.href, context)
      }
      throw error
    }
  },
  load(url, context, next) {
    if (url.startsWith('file:')) loaded.add(realpathSync(fileURLToPath(url)))
    return next(url, context)
  },
})

class Refused extends Error {}

const SPECIAL_FLOATS = {
  '-0': -0,
  NaN: Number.NaN,
  Infinity: Number.POSITIVE_INFINITY,
  '-Infinity': Number.NEGATIVE_INFINITY,
}

function decode(value) {
  if (
    value !== null &&
    typeof value === 'object' &&
    !Array.isArray(value) &&
    Object.keys(value).length === 1 &&
    Object.hasOwn(SPECIAL_FLOATS, value.$num)
  ) {
    return SPECIAL_FLOATS[value.$num]
  }
  if (Array.isArray(value)) return value.map(decode)
  return value
}

function snapshot(value) {
  if (value === undefined) return 'undefined'
  if (value === null) return 'null'
  if (typeof value === 'number') {
    if (Object.is(value, -0)) return '-0'
    if (Number.isNaN(value)) return 'NaN'
    return `num:${String(value)}`
  }
  if (typeof value === 'boolean' || typeof value === 'string') {
    return `${typeof value}:${JSON.stringify(value)}`
  }
  if (Array.isArray(value)) {
    const items = []
    for (let i = 0; i < value.length; i += 1) {
      items.push(i in value ? snapshot(value[i]) : '<hole>')
    }
    return `[${items.join(',')}]`
  }
  return `other:${Object.prototype.toString.call(value)}:${JSON.stringify(value)}`
}

function encode(value) {
  if (value === undefined || value === null || typeof value === 'boolean') return value ?? null
  if (typeof value === 'number') {
    if (Object.is(value, -0)) return { $num: '-0' }
    return Number.isFinite(value) ? value : { $num: String(value) }
  }
  if (typeof value === 'string') {
    if (!value.isWellFormed()) throw new Refused('it returns half of a surrogate pair')
    return value
  }
  if (Array.isArray(value)) return Array.from(value, encode)
  if (typeof value?.then === 'function') throw new Refused('it returns a promise')
  throw new Refused(`a value of type ${typeof value} can't be recorded`)
}

const write = process.stdout.write
let printed = false
const silent = () => {
  process.stdout.write = () => (printed = true)
}

function answer(exports, test) {
  const args = test.args.map(decode)
  const before = snapshot(args)
  let result
  let error
  let threw = false
  printed = false
  silent()
  try {
    result = exports[test.fn](...args)
  } catch (e) {
    threw = true
    error = e
  } finally {
    process.stdout.write = write
  }
  if (printed) return { refused: 'it prints' }
  if (snapshot(args) !== before) return { refused: 'it changes its arguments' }
  if (threw) {
    return { error: String(error?.message ?? error).toWellFormed(), error_type: error?.constructor?.name ?? typeof error }
  }
  try {
    return { ok: encode(result) }
  } catch (e) {
    if (e instanceof Refused) return { refused: e.message }
    throw e
  }
}

silent()
const exports = await import(pathToFileURL(source).href)
process.stdout.write = write
const file = openSync(out, 'w')
for (const line of readFileSync(0, 'utf8').split('\n')) {
  if (line) writeSync(file, JSON.stringify(answer(exports, JSON.parse(line))) + '\n')
}
const files = [...loaded].filter((path) => !/[\\/]node_modules[\\/]/.test(path))
writeSync(file, JSON.stringify({ loaded: files.sort() }) + '\n')
closeSync(file)
process.exit(0)
