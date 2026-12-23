// Lines that stay open, to hosts the server's owner allows in flint.toml: web sockets, and TCP for
// protocols of a plugin's own.
import { Promise } from './promise.js'
import { server } from './server.js'
import { text, utf8 } from './text.js'

const sockets = new Map()

/** As in a browser, but bytes come as a `Uint8Array`, and headers can be sent along. */
export class WebSocket {
  static CONNECTING = 0
  static OPEN = 1
  static CLOSING = 2
  static CLOSED = 3
  #id
  #heard = []
  readyState = 0
  onopen = null
  onmessage = null
  onerror = null
  onclose = null
  constructor(url, options = {}) {
    if (typeof options !== 'object' || Array.isArray(options)) throw new TypeError('new WebSocket takes an address and { headers }')
    this.url = String(url)
    this.#id = server.socketOpen(this.url, options.headers ?? {})
    sockets.set(this.#id, this)
  }
  send(data) {
    server.socketSend(this.#id, typeof data === 'string' ? { text: data } : { data })
  }
  close(code = 1000, reason = '') {
    if (this.readyState > 1) return
    server.socketClose(this.#id, code, reason)
    this.readyState = 2
  }
  addEventListener(type, run) {
    this.#heard.push([type, run])
  }
  removeEventListener(type, run) {
    this.#heard = this.#heard.filter(([t, r]) => t !== type || r !== run)
  }
  /** What is to be called for that. */
  static told(socket, event) {
    const listeners = [socket[`on${event.type}`], ...socket.#heard.filter(([type]) => type === event.type).map(([, run]) => run)]
    return listeners.filter(run => typeof run === 'function').map(run => () => run.call(socket, { target: socket, ...event }))
  }
}

/** News from a web socket: what of the plugin's is to be called. `undefined`: not one of these. */
export function socketNews(id, { tag, val }) {
  const socket = sockets.get(id)
  if (!socket) return undefined
  if (tag === 'message') return WebSocket.told(socket, { type: 'message', data: val.val })
  if (tag === 'open') {
    if (socket.readyState === 0) socket.readyState = 1
    return WebSocket.told(socket, { type: 'open' })
  }
  sockets.delete(id)
  socket.readyState = 3
  const broken = val.code === 1006 ? WebSocket.told(socket, { type: 'error', message: val.reason }) : []
  return [...broken, ...WebSocket.told(socket, { type: 'close', code: val.code, reason: val.reason, wasClean: val.code !== 1006 })]
}

const lines = new Map()
const ports = new Map()
/** So much may lie there that the plugin has not read. */
const MOST = 4 << 20

/** A TCP line. What comes is read piece by piece, line by line or by the number of bytes. */
class TcpLine {
  #id
  #pieces = []
  #size = 0
  #readers = []
  /** Why the line is over; `undefined` as long as it is not. */
  closed = undefined
  constructor(id, address, port) {
    this.#id = id
    this.address = address
    this.port = port
  }
  send(data) {
    server.tcpSend(this.#id, typeof data === 'string' ? utf8(data) : data)
  }
  close() {
    server.tcpClose(this.#id)
  }
  read = count => this.#want(count === undefined ? () => (this.#size ? this.#take(this.#size) : undefined) : () => (this.#size >= count ? this.#take(count) : undefined))
  readLine = () =>
    this.#want(() => {
      const end = this.#all().indexOf(10)
      return end < 0 ? undefined : text(this.#take(end + 1).subarray(0, end)).replace(/\r$/, '')
    })

  #want(look) {
    return new Promise(resolve => {
      this.#readers.push({ look, resolve })
      this.#serve()
    })
  }
  #all() {
    if (this.#pieces.length !== 1) {
      const all = new Uint8Array(this.#size)
      let at = 0
      for (const piece of this.#pieces) {
        all.set(piece, at)
        at += piece.length
      }
      this.#pieces = [all]
    }
    return this.#pieces[0]
  }
  #take(count) {
    const all = this.#all()
    this.#pieces = [all.subarray(count)]
    this.#size -= count
    return all.slice(0, count)
  }
  #serve() {
    while (this.#readers.length) {
      const [{ look, resolve }] = this.#readers
      const found = look()
      if (found === undefined && this.closed === undefined) return
      this.#readers.shift()
      resolve(found)
    }
  }
  static came(line, bytes) {
    line.#pieces.push(bytes)
    line.#size += bytes.length
    line.#serve()
    if (line.#size > MOST) {
      line.close()
      TcpLine.over(line, `more than ${MOST >> 20} MiB came that the plugin did not read`)
    }
  }
  static over(line, why) {
    lines.delete(line.#id)
    line.closed = why
    line.#serve()
  }
}

/** TCP lines, for protocols of a plugin's own. */
export const tcp = {
  /** Calls a service and waits until the line is through. An `Error` if it does not come about. */
  connect: (host, port, { tls = false } = {}) =>
    new Promise((resolve, reject) => {
      const id = server.tcpConnect(host, port, tls)
      lines.set(id, { line: new TcpLine(id, host, port), resolve, reject })
    }),
  /** Listens on a port: `called` gets a line for everybody who calls. */
  listen(port, called) {
    if (typeof called !== 'function') throw new TypeError('tcp.listen takes a port and a function for whoever calls')
    server.tcpListen(port)
    ports.set(port, called)
  },
  stopListening(port) {
    server.tcpStopListening(port)
    ports.delete(port)
  },
}

/** News from a TCP line, as `socketNews`. */
export function tcpNews(id, { tag, val }) {
  if (tag === 'caller') {
    const called = ports.get(val.port)
    if (!called) return undefined
    const line = new TcpLine(id, val.address, val.port)
    lines.set(id, { line })
    return [() => called(line)]
  }
  const known = lines.get(id)
  if (!known) return undefined
  const { line, resolve, reject } = known
  if (tag === 'open') resolve?.(line)
  else if (tag === 'data') TcpLine.came(line, val)
  else {
    TcpLine.over(line, val)
    reject?.(new Error(`${line.address}:${line.port}: ${val || 'the line was closed'}`))
  }
  return []
}
