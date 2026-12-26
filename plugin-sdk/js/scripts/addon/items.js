// The items of an add-on: food, tools, armour and all the rest.
import { missing, title } from './files.js'

const component = (all, name) => all[`minecraft:${name}`]
/** Many of them are `{ value: 3 }` or just `3`. */
const valueOf = (of, key = 'value') => (of !== null && typeof of === 'object' ? of[key] : of)
const clamp = (value, low, high) => Math.min(high, Math.max(low, value))

const tiers = { wooden: 'wood', wood: 'wood', stone: 'stone', copper: 'copper', iron: 'iron', golden: 'gold', gold: 'gold', diamond: 'diamond', netherite: 'netherite' }
const speeds = [['gold', 12], ['netherite', 9], ['diamond', 8], ['iron', 6], ['copper', 5], ['stone', 4], ['wood', 0]]
const kinds = { sword: 'sword', pickaxe: 'pickaxe', axe: 'axe', hatchet: 'axe', shovel: 'shovel', spade: 'shovel', hoe: 'hoe' }
const dug = [
  ['pickaxe', /pickaxe|'(stone|metal|rock|minecraft:stone)'|minecraft:(stone|cobblestone|iron_block|iron_ore|diamond_ore|obsidian|deepslate)$/],
  ['axe', /_axe_|'(wood|log|minecraft:planks|minecraft:logs)'|minecraft:(.*planks|.*_log|log|chest|crafting_table)$/],
  ['shovel', /shovel|'(dirt|sand|gravel|grass|snow)'|minecraft:(dirt|sand|gravel|grass|grass_block|clay|snow)$/],
  ['hoe', /hoe|'(leaves|plant|crop)'|minecraft:(.*leaves|hay_block|sponge|sculk)$/],
]
const pieces = { head: 'helmet', chest: 'chestplate', torso: 'chestplate', legs: 'leggings', feet: 'boots' }
// What vanilla has the enchantments of a slot of Bedrock's on.
const enchantedLike = {
  sword: 'iron_sword', axe: 'iron_axe', pickaxe: 'iron_pickaxe', shovel: 'iron_shovel', hoe: 'iron_hoe', bow: 'bow', crossbow: 'crossbow', spear: 'trident', shears: 'shears',
  fishing_rod: 'fishing_rod', flintsteel: 'flint_and_steel', shield: 'shield', elytra: 'elytra', armor_head: 'iron_helmet', armor_torso: 'iron_chestplate', armor_legs: 'iron_leggings', armor_feet: 'iron_boots',
}

export class Items {
  constructor(addon, names) {
    this.addon = addon
    this.names = names
    this.textures = addon.merged('textures/item_texture.json', file => file.texture_data ?? {})
    // How armour looks when it is worn.
    this.worn = new Map(addon.all(addon.resources, 'attachables').flatMap(([, file]) => {
      const about = file['minecraft:attachable']?.description
      return about ? [[about.identifier, about]] : []
    }))
  }

  icon(all, id) {
    const icon = component(all, 'icon')
    const short = typeof icon === 'string' ? icon : (icon?.textures?.default ?? icon?.texture ?? Object.values(icon?.textures ?? {})[0] ?? id.split(':').at(-1))
    const of = this.textures[short]?.textures ?? this.addon.game.item(short)
    const first = Array.isArray(of) ? of[typeof icon?.frame === 'number' ? icon.frame : 0] : of
    const path = typeof first === 'string' ? first : (first?.path ?? short)
    return this.addon.picture(path, 'middle', 512)
  }

  /** An item, as `content.items` takes it. */
  item({ description, components: all = {} }, resources = {}) {
    const { identifier: id } = description
    const name = this.names.nameOf(id)
    all = { ...resources, ...all }
    const texture = this.icon(all, id) ?? missing()
    const tags = [...(component(all, 'tags')?.tags ?? []), ...Object.keys(all).flatMap(key => (key.startsWith('tag:') ? [key.slice(4)] : []))]
    const behaviour = this.behaviour(id, all, tags)
    const hover = component(all, 'hover_text_color')
    const given = this.addon.named([valueOf(component(all, 'display_name')), `item.${id}`, `item.${id}.name`], `item.${name}`, title(name))
    // (A name of several lines is a name and what is told of it.)
    const [displayName, ...lines] = given.split(/\n|%n|~LINEBREAK~/)
    const seconds = component(all, 'fuel')
    const like = enchantedLike[component(all, 'enchantable')?.slot]
    const compost = component(all, 'compostable')
    const converts = component(all, 'food')?.using_converts_to
    const eaten = converts && this.names.item(typeof converts === 'string' ? converts : converts.item)
    return {
      name,
      displayName,
      texture,
      maxStack: component(all, 'durability') || typeof behaviour === 'object' && !behaviour.food && !behaviour.held ? 1 : clamp(valueOf(component(all, 'max_stack_size')) ?? 64, 1, 64),
      handheld: Boolean(valueOf(component(all, 'hand_equipped'))),
      glint: Boolean(valueOf(component(all, 'glint') ?? component(all, 'foil'))),
      behaviour,
      repairedBy: this.repairs(id, all),
      enchanting: like && !(behaviour.tool || behaviour.armour) ? { like: `minecraft:${like}`, value: clamp(component(all, 'enchantable').value ?? 0, 0, 255) } : undefined,
      traits: {
        description: lines.slice(0, 16),
        rarity: ['uncommon', 'rare', 'epic'].find(one => one === valueOf(component(all, 'rarity'))) ?? ({ yellow: 'uncommon', aqua: 'rare', light_purple: 'epic' })[hover?.value ?? hover] ?? 'common',
        burns: seconds ? clamp(Math.round((valueOf(seconds, 'duration') ?? 0) * 20), 0, 65535) : 0,
        composts: compost ? clamp((valueOf(compost, 'composting_chance') ?? 0) / 100, 0, 1) : 0,
        leavesEaten: behaviour.food && eaten ? eaten : undefined,
        fireproof: component(all, 'fire_resistant') !== undefined && valueOf(component(all, 'fire_resistant')) !== false,
      },
      tags: tags.filter(tag => tag.includes(':') && !tag.startsWith('minecraft:')),
    }
  }

  behaviour(id, all, tags) {
    const durability = component(all, 'durability')?.max_durability
    const worn = durability > 0 ? clamp(durability, 1, 65535) : undefined
    const use = component(all, 'use_modifiers') ?? {}
    const animation = valueOf(component(all, 'use_animation'))
    const food = component(all, 'food')
    if (food) {
      const saturation = { poor: 0.1, low: 0.3, normal: 0.6, good: 0.8, max: 1, supernatural: 1.2 }[food.saturation_modifier] ?? food.saturation_modifier ?? 0.6
      const old = valueOf(component(all, 'use_duration'))
      const effects = (food.effects ?? []).flatMap(({ name, duration = 0, amplifier = 0, chance = 1 }) => (name ? [[{ id: `minecraft:${name.replace('minecraft:', '')}`, duration: Math.round(duration * 20), amplifier, particles: true }, chance]] : []))
      return {
        food: {
          nutrition: clamp(Math.round(food.nutrition ?? 0), 0, 20),
          saturation: clamp((food.nutrition ?? 0) * saturation * 2, 0, 20),
          eatTicks: clamp(Math.round(use.use_duration ? use.use_duration * 20 : old ? (old > 20 ? old : old * 20) : 32), 1, 1200),
          alwaysEdible: Boolean(food.can_always_eat),
          drink: animation === 'drink',
          effects: effects.slice(0, 16),
        },
      }
    }

    const wearable = component(all, 'wearable') ?? (component(all, 'armor') ? { slot: '', ...component(all, 'armor') } : undefined)
    const piece = pieces[/armor\.(\w+)/.exec(wearable?.slot ?? '')?.[1]]
    if (piece) {
      const { textures = {}, geometry = {} } = this.worn.get(id) ?? {}
      const picture = textures.default && this.addon.sized(textures.default, 'whole', 512)
      // (Twice as wide as high, as the game's own are, or it is for a shape of its own.)
      const fits = picture && picture.width === 2 * picture.height && /armor|humanoid/.test(geometry.default ?? 'humanoid')
      if (picture && !fits) this.addon.note(`${id} looks like armour of iron when it is worn: its own look has a shape of its own`)
      return { armour: { piece, look: 'iron', protection: clamp(Math.round(wearable.protection ?? 0), 0, 30), toughness: 0, knockbackResistance: 0, durability: worn, worn: fits ? { texture: picture.png } : undefined } }
    }

    const damage = valueOf(component(all, 'damage'))
    const kind = this.kind(id, all, tags)
    if (kind) {
      const fastest = Math.max(0, ...(component(all, 'digger')?.destroy_speeds ?? []).map(one => one.speed ?? 0))
      const tag = tags.map(one => tiers[/^(?:minecraft:)?(\w+?)_(?:tier|tool_materials)$/.exec(one)?.[1]]).find(Boolean)
      const tier = tag ?? (fastest ? speeds.find(([, speed]) => fastest >= speed)[0] : (tiers[Object.keys(tiers).find(word => id.includes(word))] ?? 'iron'))
      return { tool: { kind, tier, durability: worn, attackDamage: damage === undefined ? undefined : clamp(damage + 1, 0, 2048) } }
    }

    const lasts = use.use_duration ? Math.round(use.use_duration * 20) : undefined
    const pose = { bow: 'bow', spear: 'spear', block: 'block', crossbow: 'crossbow', brush: 'brush', drink: 'still', eat: 'still' }[animation]
    if (pose || worn) return { held: { pose: pose ?? 'still', lasts: lasts && clamp(lasts, 1, 72000), speed: clamp(use.movement_modifier ?? 1, 0, 1), durability: worn } }
    return 'plain'
  }

  /** What kind of tool it is, if it is one. */
  kind(id, all, tags) {
    const said = tags.map(tag => kinds[/^(?:minecraft:)?is_(\w+)$/.exec(tag)?.[1]]).find(Boolean)
    if (said) return said
    const digs = JSON.stringify((component(all, 'digger')?.destroy_speeds ?? []).map(({ block }) => (typeof block === 'string' ? block : (block?.tags ?? block?.name))))
    const names = JSON.parse(digs).filter(Boolean)
    const by = dug.find(([, what]) => names.some(name => what.test(name)))?.[0]
    if (by) return by
    const named = kinds[/_(\w+?)$/.exec(id)?.[1]] ?? kinds[id.split('_').at(-1)]
    return named ?? (component(all, 'damage') !== undefined ? 'sword' : undefined)
  }

  repairs(id, all) {
    const list = component(all, 'repairable')?.repair_items?.flatMap(one => one.items ?? [])
    if (!list) return undefined
    const found = list.flatMap(item => this.addon.try(`something that repairs ${id}`, () => this.names.ingredient(item)) ?? [])
    return [...new Set(found)].slice(0, 32)
  }
}
