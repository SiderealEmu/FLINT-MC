// What the things of an add-on do in the game, beyond what Flint does for every item, block and mob of a plugin.
import { server } from '../../sdk/server.js'
import { own as scripts } from './api/core.js'

const component = (all, name) => all[`minecraft:${name}`]
const average = value => (Array.isArray(value) ? (value[0] + value[1]) / 2 : value)
const beside = { up: [0, 1, 0], down: [0, -1, 0], north: [0, 0, -1], south: [0, 0, 1], east: [1, 0, 0], west: [-1, 0, 0] }
const next = ({ dimension, x, y, z }, face) => ({ dimension, x: x + beside[face][0], y: y + beside[face][1], z: z + beside[face][2] })
const middle = ({ dimension, x, y, z }) => ({ dimension, x: x + 0.5, y, z: z + 0.5, yaw: 0, pitch: 0 })

export class Uses {
  items = new Map()
  releases = new Map()
  tables = new Set()
  seats = new Set()
  /** What a thing in the air does to whom it hits: by its entity's id. */
  flying = new Map()

  constructor(addon, names) {
    this.addon = addon
    this.names = names
    this.projectiles = new Map()
  }

  item(id, name, all) {
    const own = `${this.names.id}:${name}`
    const cooldown = component(all, 'cooldown')
    const rest = Math.round((cooldown?.duration ?? 0) * 20)
    const does = this.does(id, own, all)
    if (!does) return
    const { act, spends = true, release } = does
    const all_ = release ? this.releases : this.items
    all_.set(own, (player, hand, item, block, drawn) => {
      if (server.itemCooldown(player, own) > 0) return false
      if (act(player, hand, item, block, drawn) === undefined) return undefined
      if (rest > 0) server.setItemCooldown(player, own, rest)
      server.swingArm(player, hand)
      if (spends && player.gameMode !== 'creative') server.takeItem(player, own, 1)
      return false
    })
  }

  does(id, own, all) {
    const thrown = component(all, 'throwable')
    if (thrown) {
      const entity = component(all, 'projectile')?.projectile_entity
      return { act: player => (this.throw(player, entity, own, (thrown.launch_power_scale ?? 1) * 1.5), true) }
    }
    const shooter = component(all, 'shooter')
    if (shooter) {
      const ammunition = (shooter.ammunition ?? []).map(one => one.item?.name ?? one.item)
      const draw = (shooter.max_draw_duration || 1) * 20
      return {
        release: true,
        spends: false,
        act: (player, hand, item, block, ticks) => {
          const power = shooter.scale_power_by_draw_duration === false ? 1 : Math.min(1, ticks / draw)
          if (power < 0.1) return undefined
          for (const one of ammunition) {
            const arrow = this.names.item(one)
            if (!arrow || (player.gameMode !== 'creative' && !server.takeItem(player, arrow, 1))) continue
            this.throw(player, one, arrow, power * 3)
            return true
          }
          return undefined
        },
      }
    }
    const placer = component(all, 'entity_placer')
    if (placer) {
      const mob = this.names.mobs.get(placer.entity.replace(/<.*/, '').toLowerCase()) ?? placer.entity.replace(/<.*/, '')
      return {
        act: (player, hand, item, block) => {
          const click = block && server.clicked()
          if (!click) return undefined
          server.spawnEntity(mob, middle(next(click.pos, click.face)))
          return true
        },
      }
    }
    const block = component(all, 'block_placer')?.block
    const puts = block && this.names.item(typeof block === 'string' ? block : block.name)
    if (puts && puts !== own) {
      return {
        act: (player, hand, item, at) => {
          const click = at && server.clicked()
          const place = click && next(click.pos, click.face)
          if (!place || server.getBlock(place) !== 'minecraft:air') return undefined
          server.setBlock(place, puts)
          return true
        },
      }
    }
    return undefined
  }

  /** Something flies: one of the add-on's projectiles, or the game's. */
  throw(player, entity, item, speed) {
    const about = this.projectiles.get(entity)
    const vanilla = /^minecraft:(arrow|snowball|egg|ender_pearl|trident|wind_charge|small_fireball|fireball)$/.exec(entity)?.[0]
    const kind = vanilla ?? (/arrow/.test(entity ?? '') ? 'minecraft:arrow' : 'minecraft:snowball')
    const flies = server.shoot(player, { kind, speed: Math.min(10, about?.power !== undefined ? (speed / 1.5) * about.power : speed), spread: about?.uncertainty_base ?? 1, item, pickup: false, critical: false })
    const damage = average(about?.on_hit?.impact_damage?.damage)
    if (damage > 0) this.flying.set(flies, damage)
    if (about) scripts.called.set(flies, entity)
  }

  /** The events that something of it needs, for the plugin. */
  get events() {
    return (this.all ??= this.needed())
  }

  needed() {
    const all = {}
    const { items, releases, tables, seats, flying } = this
    if (items.size || tables.size) {
      all.onInteract = (player, hand, item, block) => {
        const at = block && server.getBlock(block)
        if (at && tables.has(at.replace(/\[.*/, ''))) {
          if (hand === 'main-hand') server.openWorkstation(player, 'crafting-table')
          return false
        }
        return item && items.get(item.id)?.(player, hand, item, block)
      }
    }
    if (releases.size) all.onItemRelease = (player, item, hand, ticks) => releases.get(item.id)?.(player, hand, item, undefined, ticks)
    if (items.size || releases.size) {
      all.onProjectileHit = (projectile, shooter, hit) => {
        const damage = flying.get(projectile.id)
        flying.delete(projectile.id)
        scripts.called.delete(projectile.id)
        if (damage && hit.tag === 'entity') server.damage(hit.val, damage, shooter === undefined ? undefined : { id: shooter })
      }
    }
    if (seats.size) {
      all.onInteractEntity = (player, entity) => {
        if (!seats.has(entity.kind) || server.vehicle(player) !== undefined) return undefined
        server.mount(player, entity)
        return false
      }
    }
    return all
  }
}
