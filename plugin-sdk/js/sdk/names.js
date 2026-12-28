// What somebody may have meant who wrote a name that there is not.
import { changes } from './asked.js'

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

/**
 * What to say to somebody who asks for `name` of the server's functions `all`: what it is called here (`table`, from
 * `flint:tables`, knows other servers' names), or what is written like it. `undefined`: nothing comes to mind.
 *
 * @param {(one: string) => string} [call] How one of them is written.
 */
export function hint(name, all, table, call = one => `server.${one}`) {
  const known = Object.entries(table ?? {})
  const find = word => known.find(([, theirs]) => theirs.split(' ').includes(word))?.[0]
  const word = name.toLowerCase().replaceAll('_', '')
  const short = word.replace(/players?/, '')
  // (`player.device`: others get it with `getDevice()`. `player.client()`: so does the server.)
  const found = find(word) ?? all.find(one => [short, `get${word}`].includes(one.toLowerCase())) ?? find(short) ?? find(`get${word}`)
  if (found && !/^[\w ]+$/.test(found)) return found
  // (`server.border`: they may want to read it or to set it.)
  const read = all.find(one => one.toLowerCase() === `get${word}`)
  const meant = found ? [...new Set([...(read ? [read] : []), ...found.split(' ')])] : close(name, all)
  return meant.length ? `did you mean ${meant.map(call).join(', ')}?` : undefined
}

/** `player.inventory.addItem('bread')`, `player.getInventory().clear()`: what somebody has is no thing of its own, but asked of them. */
export function ofInventory(of, word, table, isTheirs, call) {
  const isWhole = /item|inventory|hand|slot|contents|helmet|chestplate|leggings|boots|armou?r|full$|^first/i.test(word)
  const name = isWhole ? word : `${word}${/^(clear|empty|get)$/.test(word) ? 'Inventory' : 'Item'}`
  const said = isTheirs(name) ? `did you mean ${call(name)}?` : hint(name, [], table, call)
  return said && `there is no ${of}.${word}: ${said}`
}
export const isInventory = name => /^(get)?(inventory|equipment|armou?r)$/i.test(name)

/** What the SDK has that a plugin asks for things by name: `server`, `db`, `storage` and `console`. */
export const things = {}
/** What other servers call what `server` does. */
export const elsewhere = { calls: {} }

/** What scripts and plugins are written with, by name: the functions of `flint-plugin` among them. */
const written = ['after', 'Area', 'ask', 'cancel', 'console', 'db', 'Dice', 'every', 'fetch', 'findPlace', 'itemData', 'job', 'Noise', 'openMenu', 'plugin', 'server', 'settings', 'sleep', 'snbt', 'storage', 'text', 'whenLoaded']

const notHere = {
  module: 'a plugin says what it is with `export default plugin({ ... })`',
  require: "what another file has comes with `import name from './file.js'`, and what the server has is `server`",
  process: 'plugins run in the server and not in Node.js: `settings` are what can be set, `storage` and `db` keep things',
  window: 'plugins run in the server and not in a web page',
  Buffer: 'bytes are a Uint8Array: `utf8(text)` makes them of a text, `text(bytes)` the other way',
  XMLHttpRequest: '`await fetch(address)` asks a web page',
  world: "`server` does it, and a place says in which world: `server.setBlock({ x: 0, y: 64, z: 0, dimension: 'overworld' }, 'stone')`",
  Location: 'a place is `{ x: 0, y: 64, z: 0 }`',
  Material: "blocks, items, mobs, sounds, effects and the like are their ids: `'diamond_sword'`",
  ItemStack: "an item is its id, or `{ id: 'diamond', count: 3, name: '§bGem' }`",
  ChatColor: "colours are codes in the text, `'§aGreen'`, or `{ text: 'Green', color: 'green' }`",
  Component: "a text is just that, `{ text: '[Yes]', color: 'green', click: '/yes' }` if more belongs to it, and a list of them makes one line",
  Bukkit: '`server` does what the game does',
  Player: "players come with events and commands, `player`, and `server.findPlayer('Alex')` and `server.onlinePlayers()` give them",
  Entity: "mobs and all else that moves come with events, `mob`, and `server.spawnEntity('pig', at)` and `server.entitiesNear(at, 10)` give them",
  wait: '`await sleep(20)` waits so many ticks, `after(20, f)` runs something then, and `every(20, f)` again and again',
  refuse: "a command is given it: `({ player, args, reply, refuse }) => ...`",
  Menu: "`openMenu(player, { title: 'Shop', rows: 1, items: { 0: 'diamond', 8: 'bread' } })` shows a chest to click in",
  Form: "`await ask(player, { title: 'Where to?', buttons: ['Home', 'Spawn'] })` asks with a form",
  Scoreboard: "`player.setSidebar('Title', ['one', 'two'])` shows lines at the edge of the screen",
  BossBar: "`player.setBossBar('wave', 'Wave 3')` shows one, and `player.removeBossBar('wave')` takes it away",
  random: '`Math.random()` is one, and `new Dice(seed)` throws the same again',
}
const same = { reply: 'refuse', args: 'refuse', exports: 'module', document: 'window', fs: 'process', __dirname: 'process' }
for (const [name, others] of Object.entries({
  world: 'World level Level overworld dimension',
  Location: 'Vector Vector3 Vec3 Vec3d BlockPos Position Pos',
  Material: 'Materials Block Blocks BlockType BlockTypes Item Items ItemType ItemTypes MinecraftBlockTypes MinecraftItemTypes EntityType EntityTypes Sound Sounds Particle Particles PotionEffect PotionEffectType Effect Effects Enchantment Enchantments Biome GameMode',
  ItemStack: 'ItemBuilder ItemMeta',
  ChatColor: 'Color Colors Colour TextFormat TextColor NamedTextColor Formatting',
  Component: 'TextComponent Text RawText RawMessage MiniMessage',
  Bukkit: 'Server Minecraft MinecraftServer mc game Game api API system System',
  wait: 'delay setTicks Timer Task Scheduler BukkitRunnable runTaskLater runTaskTimer',
  Menu: 'Inventory InventoryMenu InventoryHolder Gui GUI ChestGui ChestGUI ChestMenu ItemMenu MenuBuilder createInventory',
  Form: 'ActionFormData ModalFormData MessageFormData ActionForm ModalForm SimpleForm CustomForm FormBuilder',
  Scoreboard: 'Sidebar ScoreboardManager',
  BossBar: 'Bossbar bossbar createBossBar',
  random: 'Random rand randint randomInt ThreadLocalRandom',
}))
  for (const other of others.split(' ')) same[other] = name

/** What there is in place of a module that a script cannot import. */
export function inPlaceOf(module) {
  const [name] = module.replace(/^node:/, '').split('/')
  if (/^@minecraft\/server-ui/.test(module)) return '`await ask(player, { title, body, buttons })` asks with a form'
  if (name === '@minecraft') return 'what the game does is `server` here, and events are functions of the plugin, such as onJoin(player) { ... }'
  if (/^(fs|path|os|process|child_process|worker_threads)$/.test(name)) return notHere.process
  if (/^(https?|axios|node-fetch|undici|request|got)$/.test(name)) return notHere.XMLHttpRequest
  if (/sqlite|^(mysql2?|pg|mongodb|mongoose|knex|sequelize|lowdb)$/.test(name)) return '`db` is a database of the plugin\'s own, and `storage` keeps things by their names'
  if (/^(util|events|buffer|crypto|timers|assert|url|stream|net|ws)$/.test(name)) return 'plugins run in the server and not in Node.js'
  return 'a package from npm needs a plugin that is built (`flint-plugin build`)'
}

/** Where events and commands go, for whoever has another server's way in mind. */
const belongs = name =>
  /^(on|once|events?|add(Event)?Listener|listen|subscribe|(register|Plugin)?(Events?|Listeners?))$/.test(name)
    ? 'events are functions of the plugin, such as onJoin(player) { ... } beside its name'
    : /^((add|register|create|define)?commands?|cmd|Command(Executor)?)$/i.test(name)
      ? 'commands belong to the plugin, such as commands: { heal: ({ player }) => { ... } } beside its name'
      : /^(Command|Usage|Argument|Player|User)\w*(Error|Exception)$/.test(name)
        ? "a command says why not with `refuse('Not now')`, which stands beside `reply`"
        : undefined

/** Whether a name is one that others have, and plugins have something else for: `process`, `Material`. */
export const isElsewhere = name => Object.hasOwn(notHere, same[name] ?? name)

/** What to write in place of a name that stands alone and means nothing. */
export function undefinedName(name) {
  if (belongs(name)) return `there is no ${name}: ${belongs(name)}`
  if (/^_*(log|logger|logging|print|println)$/i.test(name)) return `there is no ${name}: \`console.log(...)\` writes into the log, and \`console.warn(...)\` a warning`
  const why = notHere[same[name] ?? name]
  if (why) return `there is no ${name} here: ${why}`
  const called = Object.keys(things.server ?? {}).filter(one => apart(name.toLowerCase(), one.toLowerCase()) <= Math.floor(name.length / 5))
  const meant = [...called.map(one => `server.${one}`), ...close(name, written)].slice(0, 3)
  const said = meant.length ? `did you mean ${meant.join(', ')}?` : hint(name, [], elsewhere.calls)
  return said && `there is no ${name}: ${said}`
}

/** What is wrong with asking for `things[of][name]`, if there is no such thing. */
export function missing(of, name) {
  if (!Object.hasOwn(things, of) || name in things[of]) return undefined
  if (of === 'server' && belongs(name)) return `there is no server.${name}: ${belongs(name)}`
  if (of === 'server' && written.includes(name)) return `there is no server.${name}: \`${name}\` stands by itself, without \`server\``
  if (of === 'db') return `there is no db.${name}: did you mean db.all(sql, ...) or db.get(sql, ...), which ask, or db.run(sql, ...), which changes something?`
  const all = Object.keys(things[of])
  const said = hint(name, all, of === 'server' && elsewhere.calls, one => `${of}.${one}`)
  return `there is no ${of}.${name}${said ? `: ${said}` : all.length < 9 ? `, but ${all.join(', ')}` : ''}`
}

// What nobody calls something of their own that they keep with a player.
const never = { hp: 'health', hunger: 'food', foodlevel: 'food', gamemode: 'gameMode', position: 'location' }
/** Whether `player[name] = ...` makes something of the plugin's own. */
export const isOwn = name => !Object.hasOwn(never, name.toLowerCase())
/** What to write for `player.health = 20`, which changes nothing: it is only what the server said. */
export function onlySaid(of, name) {
  if (!isOwn(name) && !Object.hasOwn(changes, name)) return `there is no ${of}.${name}, and to set it changes nothing in the game: ${onlySaid(of, never[name.toLowerCase()]).split(': ')[1]}`
  if (!Object.hasOwn(changes, name) && name !== 'opLevel') return undefined
  return `${of}.${name} is only what the server said, and to set it changes nothing in the game: ${name === 'opLevel' ? `server.setOperator(${of}.name, ...)` : `${of}.${changes[name]}(...)`} does`
}
/** The same for a name that tells nothing but what it sounds like. */
export const onlyTold = (of, name) => (/^(p|pl)$|player|entity|mob|victim|target|killer|attacker/i.test(of) ? onlySaid(of, name) : undefined)

/** What `of.name` is not, if something of it was asked for (`event.player.name`). `undefined`: nothing comes to mind. */
export function nothingAt(of, name, call) {
  if (/^(event|evt|ev|e)$/.test(of)) return `there is no ${of}.${name}: an event is told of everything by itself, such as onJoin(player) { ... } and onBlockBreak(player, pos, block) { ... }`
  return missing(of, name) ?? askedOf(of, name, call)
}

/** What to write for `heal(call) { call.setHealth(20) }`. */
export const notOfCall = name => `a command is given its call first, which has no ${name}: \`({ player }) => ...\` takes the player out of it, and that has player.${name}`

/** What to write for `player.heal()` and the like: whom it is about comes first. `undefined`: it may be the plugin's own. */
export function askedOf(of, name, call) {
  if (!/^(p|pl|e|who|sender|source|bukkit|mc)$|player|entity|mob|victim|target|killer|attacker|world|level/i.test(of)) return undefined
  const said = hint(name, [], elsewhere.calls, call)
  return said && `there is no ${of}.${name}: ${said}`
}

/** What a function calls the things it is given: `heal(player, args) { ... }`. `undefined`: one is taken apart there. (`player2` is a
 * `player` in a function within another, once a plugin is built.) */
export const paramsOf = run =>
  between(run)
    .replace(/\{[^}]*\}|\[[^\]]*\]/g, '')
    .split(',')
    .map(one => /^\s*([\w$]+?)\d*(?![\w$])/.exec(one)?.[1])
/** Whether it takes what it is told in one, by its names: `({ player, npc }) => ...`. */
export const takesParts = run => /^\s*\{/.test(between(run))
/** What it takes out of what it is told in one: `player, npc`. */
export const partsTaken = run => /^\s*\{([^}]*)\}/.exec(between(run))?.[1] ?? ''
/** What stands between the brackets of a function. */
function between(run) {
  const source = Function.prototype.toString.call(run)
  const [params = ''] = [/^(?:async\s+)?([\w$]+)\s*=>/, /^[^(]*\(([^)]*)/].map(form => form.exec(source)?.[1]).filter(found => found !== undefined)
  // (What waits for something is written another way before the engine gets it: `heal() { return $async(this, arguments, function* (player) {`.)
  return /^\s*((\.\.\.\$a|_\d+(\s*,\s*_\d+)*)\s*)?$/.test(params) ? (/^[^(]*\([^)]*\)\s*(?:=>|\{\s*return)\s*(?:\$|__)async\w*\([^(]*\(([^)]*)/.exec(source)?.[1] ?? '') : params
}
