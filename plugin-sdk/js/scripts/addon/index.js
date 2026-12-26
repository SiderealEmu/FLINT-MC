// A Bedrock add-on as a plugin: `plugins/gems.mcaddon`, as it was downloaded. What it adds becomes what a plugin
// adds, so that players of both editions have it.
import { convert } from '../../sdk/convert.js'
import { server } from '../../sdk/server.js'
import { trace } from '../../sdk/globals.js'
import { events as known } from 'flint:tables'
import * as api from './api/index.js'
import { Addon, versionOf } from './files.js'
import { Blocks } from './blocks.js'
import { GameLooks } from './game-looks.js'
import { Items } from './items.js'
import { Jigsaws } from './jigsaws.js'
import { landOf } from './land.js'
import { Loot } from './loot.js'
import { Mobs } from './mobs.js'
import { Names } from './names.js'
import { gameBiomes, ownBiomes } from './own-biomes.js'
import { withOwn } from './nbt.js'
import { Particles } from './particles.js'
import { recipesOf } from './recipes.js'
import { geometries } from './shapes.js'
import { Sounds } from './sounds.js'
import { Trades } from './trades.js'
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

/** The pictures of the resource packs that scripts name, for the buttons of their forms: `[[path, icon]]`. */
function picturesIn(addon, names, code) {
  const paths = new Set([...code.matchAll(/\btextures\/[\w/.-]*\w/g)].map(([path]) => path.replace(/\.png$/, '')))
  return [...paths].flatMap(path => {
    const texture = addon.picture(path, 'square', 64)
    return texture ? [[path, { name: names.nameOf(path.slice('textures/'.length).replace(/[^\w]/g, '_')), texture }]] : []
  })
}

/** `[[name, path]]` of all its functions. */
const functionsIn = addon => addon.behaviours.flatMap(pack => pack.below('functions', '.mcfunction').map(file => [file.slice('functions/'.length, -'.mcfunction'.length), pack.folder + file]))

function contentOf(addon, names, uses, scripts) {
  const changed = []
  const [items, blocks, mobs] = [
    ['items', 'minecraft:item'],
    ['blocks', 'minecraft:block'],
    ['entities', 'minecraft:entity'],
  ].map(([folder, key]) => things(addon, folder, key).filter(([id, [, thing]]) => {
    if (!/^minecraft:/.test(id)) return true
    // (Of the game's own mobs much can be changed, of its items and blocks nothing.)
    if (folder === 'entities') changed.push(thing)
    else addon.note(`${id} stays as it is: an add-on's changes to the game's own ${folder} are not taken`)
    return false
  }))
  for (const [id] of [...items, ...blocks]) names.add(id)
  for (const [id, [, mob]] of mobs) {
    names.addMob(id)
    const projectile = mob.components?.['minecraft:projectile']
    if (projectile) uses.projectiles.set(id, projectile)
  }

  const functions = [...new Map(functionsIn(addon).map(([name, path]) => [name.toLowerCase(), [name, addon.text(path)]])).values()]
  const runs = scripts.length + functions.length > 0
  const tablesOf = ({ components = {}, component_groups: groups = {} }) => [components, ...Object.values(groups)].map(one => one['minecraft:loot']?.table)
  const loot = new Loot(addon, names, [...mobs.map(([, [, mob]]) => mob), ...changed].flatMap(mob => tablesOf(mob).filter(Boolean)))
  loot.overGames()
  const trades = new Trades(addon, names, loot)
  trades.overGames()
  const shapes = geometries(addon)
  const sounds = new Sounds(addon, names)
  const makeItems = new Items(addon, names)
  const makeBlocks = new Blocks(addon, names, shapes, loot, runs)
  const particles = new Particles(addon, names)
  const makeMobs = new Mobs(addon, names, shapes, loot, sounds, makeItems, particles, trades)
  const made = { items: [], blocks: [], mobs: [], mobChanges: [], recipes: [], particles: [], tags: [], icons: [], worldFiles: [] }
  const type = { items: 'CustomItem', blocks: 'CustomBlock', mobs: 'CustomMob', mobChanges: 'MobChange', recipes: 'CustomRecipe', particles: 'CustomParticle' }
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
  // (Where mobs turn up and things grow is said by the tags of biomes, these among them.)
  const biomes = ownBiomes(addon, names, makeBlocks.states, sounds)
  for (const [id, [, entity]] of mobs) {
    // (What only flies is thrown: see uses.js.)
    if (uses.projectiles.has(id)) continue
    add('mobs', id, () => {
      const { mob, seat } = makeMobs.mob(entity)
      if (seat) uses.seats.add(`${names.id}:${mob.name}`)
      return mob
    })
  }
  makeMobs.compare(changed)
  for (const mob of changed) add('mobChanges', mob.description.identifier, () => makeMobs.change(mob) ?? [])
  for (const id of makeMobs.rulesOfTheGames()) add('mobChanges', id, () => makeMobs.changedPlaces(id) ?? [])
  const taken = new Set()
  for (const [path, file] of addon.all(addon.behaviours, 'recipes')) {
    const id = Object.values(file).find(one => one?.description)?.description.identifier ?? path
    let name = names.nameOf(id)
    while (taken.has(name)) name += '_'
    taken.add(name)
    add('recipes', path, () => recipesOf(names, file, name))
  }
  const others = addon.try("what it changes in the game's own biomes", () => gameBiomes(addon, sounds)) ?? []
  made.worldFiles.push(...[...biomes.files, ...others].map(file => convert('WorldFile', file, file.path)))
  made.tags.push(...biomes.tags)
  // (A script can give anything out of its loot tables, and so can the chests of its structures.)
  for (const path of loot.tables.keys()) addon.try(path, () => void loot.named(path))
  const jigsaws = new Jigsaws(addon, names)
  const structure = file => withOwn(addon.bytes(file), names, makeBlocks.states, path => loot.named(path), pool => jigsaws.own('template_pool', pool))
  const { land, ...features } = landOf(addon, names, makeBlocks.states, structure)
  jigsaws.build(features.template, features.feature, makeBlocks.states, path => loot.named(path))
  made.worldFiles.push(...[...loot.files, ...trades.files.values(), ...features.files, ...jigsaws.files].map(file => convert('WorldFile', file, file.path)))
  if (runs) {
    const code = [...scripts.flatMap(pack => pack.below('scripts', '.js').map(file => addon.text(pack.folder + file))), ...functions.map(([, text]) => text)].join('\n')
    const parts = new Map(mobs.map(([id, [, entity]]) => {
      const begins = []
      makeMobs.components(entity, begins)
      const { components = {}, component_groups: groups = {}, events = {}, description } = entity
      return [id.toLowerCase(), { components, groups, events, properties: description.properties ?? {}, begins }]
    }))
    const pictures = picturesIn(addon, names, code)
    made.icons.push(...pictures.map(([, icon]) => icon))
    // (A script can play any of its sounds, and so can a function.)
    const heard = new Map(Object.keys(sounds.definitions).map(sound => [sound, sounds.id(sound)]))
    api.about({
      addon, names, scripts, structure, loot: loot.made, states: makeBlocks.states, projectiles: uses.projectiles,
      sounds: { id: sound => heard.get(sound) },
      biomes: biomes.ids,
      features,
      jigsaws,
      particles: new Map([...particles.all].map(([id, { name }]) => [id, `${names.id}:${name}`])),
      icons: new Map(pictures.map(([path, icon]) => [path, `${names.id}:${icon.name}`])),
      items: new Map(items.map(([id, [, item]]) => [id.toLowerCase(), item.components ?? {}])),
      blocks: new Map(blocks.map(([id, [, { components = {}, permutations = [] }]]) => [id.toLowerCase(), { components, permutations }])),
      mobs: parts,
    })
    made.tags.push(...api.familyTags(code + JSON.stringify([...parts.values()].map(mob => mob.events))))
    const everyTick = addon.behaviours.flatMap(({ folder }) => (addon.known.has(`${folder}functions/tick.json`) ? (addon.json(`${folder}functions/tick.json`)?.values ?? []) : []))
    made.worldFiles.push(...api.functionsOf(functions, everyTick, code))
  }

  // (What scripts and functions may ask for by its name, or else what mobs give off.)
  for (const one of runs ? particles.all.values() : particles.used) add('particles', one.name, () => one)
  const languages = [...addon.languages].map(([language, texts]) => ({ language, texts: JSON.stringify(texts) }))
  const looks = new GameLooks(addon)
  addon.try("what its resource packs change of the game's own", () => looks.read(namedBy(addon, blocks)))
  return { ...made, models: makeBlocks.models, land, sounds: sounds.made, languages, packFiles: looks.packFiles, found: looks.found }
}

/** Whether a thing of the add-on's own names this: its shape, a movement. */
function namedBy(addon, blocks) {
  let all
  return name => {
    all ??= JSON.stringify([
      blocks.map(([, [, block]]) => block),
      ...['entity', 'attachables'].map(folder => addon.all(addon.resources, folder).map(([, file]) => file['minecraft:client_entity'] ?? file['minecraft:attachable']).filter(one => !/^minecraft:/.test(one?.description?.identifier ?? 'minecraft:'))),
    ])
    return all.includes(`"${name}"`)
  }
}

// What the SDK answers itself, or nobody asks scripts.
const elsewhere = new Set(['onCommand', 'onComplete', 'onWord', 'onTimer', 'onFormResponse', 'onMenuClick', 'onMenuClose', 'onPlaceFound', 'onHttpResponse', 'onSocket', 'onTcp', 'onJobDone', 'onJobProgress'])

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
  const scripts = addon.behaviours.filter(pack => pack.script)
  const runs = scripts.length > 0 || functionsIn(addon).length > 0
  let found
  let broken
  const content = () => {
    const { found: looks, ...made } = contentOf(addon, names, uses, scripts)
    const things = [plural(made.items.length, 'item'), plural(made.blocks.length, 'block'), plural(made.mobs.length, 'mob'), plural(made.recipes.length, 'recipe')]
    // (A pack of pictures has none of these.)
    found = [...(addon.behaviours.length || !looks.length ? things : []), ...looks]
    // (To read what scripts are takes longer than a plugin has to start.)
    if (scripts.length) {
      try {
        api.prepare()
      } catch (error) {
        broken = error
      }
    }
    addon.forget(!runs)
    return made
  }
  // (Its things are only known once their files were read. An event none of them needs is not sent again.)
  const event = name => (...given) => (uses.events[name] ? uses.events[name](...given) : 'unhandled')
  const told = name => (...given) => {
    const usual = uses.events[name]
    const does = name === 'onInteract' ? (...click) => api.own.uses.interact?.(...click) ?? usual?.(...click) : usual
    if (usual || api.isWanted(name)) return api.told(name, given, does)
    // (The SDK hears of who leaves as well.)
    return name === 'onQuit' ? undefined : 'unhandled'
  }
  const names_ = scripts.length ? Object.keys(known).filter(name => /^on[A-Z]/.test(name) && !elsewhere.has(name)) : ['onInteract', 'onItemRelease', 'onProjectileHit', 'onInteractEntity']
  return {
    name: clean(header.name).replace(/\s*[-|([]*\s*\b(BP|RP|Behaviou?r Pack|Resource Pack|Behaviou?r|Resources?)\b[)\]]*\s*$/i, '') || addon.id,
    description: clean(header.description).slice(0, 200),
    version: versionOf(header.version),
    authors: (metadata.authors ?? []).map(String),
    content: Object.assign(content, { later: true }),
    ...Object.fromEntries(names_.map(name => [name, scripts.length ? told(name) : event(name)])),
    ...(runs && { onCommand: api.command, disable: api.stop }),
    enable() {
      if (found) server.log('info', `an add-on for Bedrock, for players of both editions: ${found.join(', ')}`)
      for (const note of [...addon.notes].slice(0, 40)) server.log('warn', note)
      if (addon.notes.size > 40) server.log('warn', `and ${addon.notes.size - 40} more like these`)
      if (!runs) return
      // (Without them, the rest of it is there all the same.)
      try {
        if (broken) throw broken
        api.start()
      } catch (error) {
        server.log('error', `its scripts do not run: ${trace(error)}`)
      }
    },
  }
}
