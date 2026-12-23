// Web requests, for hosts the server's owner allows in flint.toml.
import { server } from './server.js'
import { text } from './text.js'

const waiting = new Map()

class Headers {
  #all
  constructor(pairs) {
    this.#all = pairs.map(([name, value]) => [name.toLowerCase(), value])
  }
  get(name) {
    const values = this.#all.filter(([known]) => known === name.toLowerCase()).map(([, value]) => value)
    return values.length ? values.join(', ') : null
  }
  has = name => this.get(name) !== null
  entries = () => this.#all[Symbol.iterator]()
  forEach = run => this.#all.forEach(([name, value]) => run(value, name, this))
  ;[Symbol.iterator] = this.entries
}

class Response {
  #body
  constructor(url, { status, headers, body }) {
    this.url = url
    this.status = status
    this.ok = status >= 200 && status < 300
    this.headers = new Headers(headers)
    this.#body = body
  }
  bytes = async () => this.#body
  arrayBuffer = async () => this.#body.slice().buffer
  text = async () => text(this.#body)
  json = async () => JSON.parse(text(this.#body))
}

/** As in a browser: `const news = await (await fetch('https://example.com/news.json')).json()`. */
export function fetch(url, { method = 'GET', headers = {}, body, timeoutMs } = {}) {
  return new Promise((resolve, reject) => {
    url = String(url)
    const request = server.httpSend({ method: method.toUpperCase(), url, headers, body, timeoutMs })
    waiting.set(request, { url, resolve, reject })
  })
}

/** Gives an answer to the `fetch` that waits for it, if one does. */
export function answered(request, response) {
  const asked = waiting.get(request)
  if (!asked) return false
  waiting.delete(request)
  if (response.tag === 'ok') asked.resolve(new Response(asked.url, response.val))
  else asked.reject(new Error(`${asked.url}: ${response.val}`))
  return true
}
