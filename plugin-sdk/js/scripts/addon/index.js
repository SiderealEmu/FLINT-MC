// A Bedrock add-on as a plugin: `plugins/gems.mcaddon`, as it was downloaded. What it adds becomes what a plugin
// adds, so that players of both editions have it.
import { convert } from '../../sdk/convert.js'
import { server } from '../../sdk/server.js'
import { Addon, versionOf } from './files.js'
import { Blocks } from './blocks.js'
import { Items } from './items.js'
import { oresOf } from './land.js'
import { Loot } from './loot.js'
import { Mobs } from './mobs.js'
import { Names } from './names.js'
import { recipesOf } from './recipes.js'
import { geometries } from './shapes.js'
import { Sounds } from './sounds.js'
import { Uses } from './uses.js'

const plural = (n, one, more = `${one}s`) => `${n} ${n === 1 ? one : more}`

/** The things of a kind in the files of a folder: `[path, thing]`, each once by its id. */
function things(addon, folder, key) {
  const all = new Map()
  for (const [path, file] of addon.all(addon.behaviours, folder)) {
    const id = file[key]?.description?.identifier
    if (typeof id === 'string') all.set(id, [path, file[key]])
  }
  return [...all]
}

function contentOf(addon, names, uses) {
  const [items, blocks, mobs] = [
    ['items', 'minecraft:item'],
    ['blocks', 'minecraft:block'],
    ['entities', 'minecraft:entity'],
  ].map(([folder, key]) => things(addon, folder, key).filter(([id]) => {
    // (What it would change of the game's own things stays as it is.)
    if (!/^minecraft:/.test(id)) return true
    addon.note(`${id} stays as it is: an add-on's changes to the game's own things are not taken`)
    return false
  }))
  for (const [id] of [...items, ...blocks]) names.add(id)
  for (const [id, [, mob]] of mobs) {
    names.addMob(id)
    const projectile = mob.components?.['minecraft:projectile']
    if (projectile) uses.projectiles.set(id, projectile)
  }

  const loot = new Loot(addon, names)
  const shapes = geometries(addon)
  const sounds = new Sounds(addon, names)
  const makeItems = new Items(addon, names)
  const makeBlocks = new Blocks(addon, names, shapes, loot)
  const makeMobs = new Mobs(addon, names, shapes, loot, sounds, makeItems)
  const made = { items: [], blocks: [], mobs: [], recipes: [], tags: [] }
  const type = { items: 'CustomItem', blocks: 'CustomBlock', mobs: 'CustomMob', recipes: 'CustomRecipe' }
  // (What is wrong with one is told, and the others are there all the same.)
  const add = (kind, what, make) => addon.try(what, () => void made[kind].push(...[make()].flat().map(one => convert(type[kind], one, what))))

  // The resource pack says how items look that were written before 1.16.100.
  const old = new Map(addon.all(addon.resources, 'items').flatMap(([, file]) => {
    const item = file['minecraft:item']
    return item ? [[item.description?.identifier, item.components]] : []
  }))
  const ofBlocks = new Map(blocks.map(([id]) => [id, undefined]))
  for (const [id, [, item]] of items) {
    add('items', id, () => {
      const { tags, ...one } = makeItems.item(item, old.get(id))
      for (const tag of tags) made.tags.push({ kind: 'item', tag, members: [`${names.id}:${one.name}`] })
      if (ofBlocks.has(id)) {
        ofBlocks.set(id, one)
        return []
      }
      uses.item(id, one.name, item.components ?? {})
      return one
    })
  }
  for (const [id, [, block]] of blocks) {
    add('blocks', id, () => {
      const one = makeBlocks.block(block, ofBlocks.get(id))
      if (block.components?.['minecraft:crafting_table']) uses.tables.add(`${names.id}:${one.name}`)
      return one
    })
  }
  for (const [id, [, entity]] of mobs) {
    // (What only flies is thrown: see uses.js.)
    if (uses.projectiles.has(id)) continue
    add('mobs', id, () => {
      const { mob, seat } = makeMobs.mob(entity)
      if (seat) uses.seats.add(`${names.id}:${mob.name}`)
      return mob
    })
  }
  const taken = new Set()
  for (const [path, file] of addon.all(addon.behaviours, 'recipes')) {
    const id = Object.values(file).find(one => one?.description)?.description.identifier ?? path
    let name = names.nameOf(id)
    while (taken.has(name)) name += '_'
    taken.add(name)
    add('recipes', path, () => recipesOf(names, file, name))
  }
  const land = oresOf(addon, names)
  const folders = addon.behaviours.flatMap(pack => (pack.below('functions', '.mcfunction').length ? ['its functions'] : []))
  if (addon.behaviours.some(pack => pack.script)) folders.push('its scripts')
  for (const what of new Set(folders)) addon.note(`${what} do not run`)

  const languages = [...addon.languages].map(([language, texts]) => ({ language, texts: JSON.stringify(texts) }))
  return { ...made, models: makeBlocks.models, land, sounds: sounds.made, languages }
}

/** The plugin that an add-on with these files is. */
export function addonOf(files) {
  const addon = new Addon(files)
  const main = addon.behaviours[0] ?? addon.resources[0]
  if (!main) throw new TypeError('this is no add-on: no manifest.json in it says that it is a behaviour pack or a resource pack')
  const { header = {}, metadata = {} } = main.manifest
  const names = new Names(addon.id)
  const uses = new Uses(addon, names)
  const said = text => addon.say(text ?? '') ?? text ?? ''
  const clean = text => said(text).replace(/§./g, '').replace(/\s+/g, ' ').trim()
  let found
  const content = () => {
    const made = contentOf(addon, names, uses)
    found = [plural(made.items.length, 'item'), plural(made.blocks.length, 'block'), plural(made.mobs.length, 'mob'), plural(made.recipes.length, 'recipe')]
    addon.forget()
    return made
  }
  // (Its things are only known once their files were read. An event none of them needs is not sent again.)
  const event = name => (...given) => (uses.events[name] ? uses.events[name](...given) : 'unhandled')
  return {
    name: clean(header.name).replace(/\s*[-|([]*\s*\b(BP|RP|Behaviou?r Pack|Resource Pack|Behaviou?r|Resources?)\b[)\]]*\s*$/i, '') || addon.id,
    description: clean(header.description).slice(0, 200),
    version: versionOf(header.version),
    authors: (metadata.authors ?? []).map(String),
    content: Object.assign(content, { later: true }),
    ...Object.fromEntries(['onInteract', 'onItemRelease', 'onProjectileHit', 'onInteractEntity'].map(name => [name, event(name)])),
    enable() {
      if (found) server.log('info', `an add-on for Bedrock, for players of both editions: ${found.join(', ')}`)
      for (const note of [...addon.notes].slice(0, 40)) server.log('warn', note)
      if (addon.notes.size > 40) server.log('warn', `and ${addon.notes.size - 40} more like these`)
    },
  }
}
