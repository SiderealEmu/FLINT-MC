// Whose a name in an add-on is: one of its own things, or the game's, by its Java name.
import * as host from 'flint:script/source'

const plain = name => name.toLowerCase().replace(/[^a-z0-9_]/g, '_')

export class Names {
  /** Items and blocks (which are items too) of the add-on by the ids it gives them: `cool:ruby`. */
  own = new Map()
  mobs = new Map()
  found = new Map()

  constructor(id) {
    this.id = id
  }

  /** The name in the plugin of something the add-on calls `cool:ruby`: `ruby`. What another prefix has keeps it. */
  nameOf(id) {
    const [space, ...rest] = id.includes(':') ? id.split(':') : ['', id]
    const name = rest.join('_')
    return !space || space.toLowerCase().replace(/[^a-z0-9-]+/g, '_') === this.id || space === 'minecraft' ? plain(name) : `${plain(space)}_${plain(name)}`
  }

  add(id) {
    const name = this.nameOf(id)
    this.own.set(id.toLowerCase(), `${this.id}:${name}`)
    return name
  }

  addMob(id) {
    const name = this.nameOf(id)
    this.mobs.set(id.toLowerCase(), `${this.id}:${name}`)
    return name
  }

  /** An item or block by whatever name Bedrock's files have for it (`minecraft:planks` and its data): Java's id, or undefined. */
  item(id, data = 0) {
    if (typeof id !== 'string') return undefined
    const [name, more] = id.toLowerCase().split(/:(?=\d+$)/)
    const own = this.own.get(name)
    if (own) return own
    const of = more === undefined ? data : Number(more)
    const key = `${name} ${of}`
    if (!this.found.has(key)) this.found.set(key, name.includes(':') && !name.startsWith('minecraft:') ? undefined : host.javaItem(name, of > 0 && of < 32767 ? of : 0))
    return this.found.get(key)
  }

  /** The same for one that has to be there. */
  sure(id, data) {
    const found = this.item(id, data)
    if (!found) throw new Error(`there is no ${id}`)
    return found
  }

  /** What a recipe or a list of repairs takes: `{ item, data }`, `{ tag }` or an id. */
  ingredient(of) {
    if (typeof of === 'string') return this.sure(of)
    if (typeof of?.tag === 'string') return `#${of.tag.includes(':') ? of.tag : `minecraft:${of.tag}`}`
    return this.sure(of?.item ?? of?.name, of?.data)
  }
}
