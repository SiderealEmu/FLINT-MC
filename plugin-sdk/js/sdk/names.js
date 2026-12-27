// What somebody may have meant who wrote a name that there is not.

/** How many letters have to change, come or go (two that changed places are one) to make `b` of `a`. */
function apart(a, b) {
  let [before, last] = [[], Array.from({ length: b.length + 1 }, (_, i) => i)]
  for (let i = 1; i <= a.length; i++) {
    const now = [i]
    for (let j = 1; j <= b.length; j++) {
      now[j] = Math.min(last[j] + 1, now[j - 1] + 1, last[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1))
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) now[j] = Math.min(now[j], before[j - 2] + 1)
    }
    ;[before, last] = [last, now]
  }
  return last[b.length]
}

// What is done says less than what it is done with.
const deeds = new Set(['add', 'clear', 'get', 'give', 'has', 'hide', 'is', 'on', 'play', 'remove', 'send', 'set', 'show', 'stop', 'take', 'with', 'from', 'all'])
const words = name => name.split(/(?=[A-Z])/).map(word => word.toLowerCase().replace(/s$/, ''))
/** How far apart the words of two names are, if they are about the same thing: `giveEffect` and `addEffect`. */
function unlike(a, b) {
  const [ours, theirs] = [words(a), words(b)]
  const same = ours.filter(word => theirs.includes(word))
  return same.some(word => !deeds.has(word)) ? ours.length + theirs.length - 2 * same.length : Infinity
}

/** Up to three of `all` that are most like `name`: a few letters off, with it in them, or about the same thing. */
export function close(name, all) {
  const wanted = name.toLowerCase()
  const most = Math.max(1, Math.floor(wanted.length / 4))
  return all
    .map(one => {
      const own = one.toLowerCase()
      const far = apart(wanted, own)
      if (far <= most) return [far, one]
      const holds = wanted.length > 3 && own.includes(wanted) || own.length > 3 && wanted.includes(own)
      return [holds ? 10 + Math.abs(own.length - wanted.length) : 100 + unlike(name, one), one]
    })
    .filter(([far]) => far < Infinity)
    .sort(([a], [b]) => a - b)
    .slice(0, 3)
    .map(([, one]) => one)
}

/** What the SDK has that a plugin asks for things by name: `server`, `db`, `storage` and `console`. */
export const things = {}

/** What scripts and plugins are written with, by name: the functions of `flint-plugin` among them. */
const written = ['after', 'Area', 'ask', 'cancel', 'console', 'db', 'Dice', 'every', 'fetch', 'findPlace', 'job', 'Noise', 'openMenu', 'plugin', 'server', 'settings', 'sleep', 'storage', 'text']

const elsewhere = {
  module: 'a plugin says what it is with `export default plugin({ ... })`',
  require: "what another file has comes with `import name from './file.js'`, and what the server has is `server`",
  process: 'plugins run in the server and not in Node.js: `settings` are what can be set, `storage` and `db` keep things',
  window: 'plugins run in the server and not in a web page',
  Buffer: 'bytes are a Uint8Array: `utf8(text)` makes them of a text, `text(bytes)` the other way',
  XMLHttpRequest: '`await fetch(address)` asks a web page',
}
const same = { exports: 'module', document: 'window', fs: 'process', __dirname: 'process' }

/** What to write in place of a name that stands alone and means nothing. */
export function undefinedName(name) {
  const why = elsewhere[same[name] ?? name]
  if (why) return `there is no ${name} here: ${why}`
  const called = Object.keys(things.server).filter(one => apart(name.toLowerCase(), one.toLowerCase()) <= Math.floor(name.length / 5))
  const meant = [...called.map(one => `server.${one}`), ...close(name, written)].slice(0, 3)
  return meant.length ? `there is no ${name}: did you mean ${meant.join(', ')}?` : undefined
}

/** What is wrong with asking for `things[of][name]`, if there is no such thing. */
export function missing(of, name) {
  if (!Object.hasOwn(things, of) || name in things[of]) return undefined
  if (of === 'server' && /^(on|once|addListener|addEventListener|listen|subscribe)$/.test(name)) return `there is no server.${name}: events are functions of the plugin, such as onJoin(player) { ... } beside its name`
  if (of === 'server' && /^(command|addCommand)$/.test(name)) return `there is no server.${name}: commands belong to the plugin, such as commands: { heal: ({ player }) => { ... } } beside its name`
  const all = Object.keys(things[of])
  const meant = close(name, all).map(one => `${of}.${one}`)
  return `there is no ${of}.${name}${meant.length ? `: did you mean ${meant.join(', ')}?` : all.length < 9 ? `, but ${all.join(', ')}` : ''}`
}
