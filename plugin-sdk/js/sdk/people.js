// A player is one thing, however often the server tells of them: `first === player`, `playing.has(player)` and what is
// written on them, `player.kills = 3`, are as anybody expects. Who is kept for later tells how they are then.

// What the server said of them, on those who are told of anew.
const news = Symbol('news')
// (Every time Flint calls the plugin is another turn. What was said in an earlier one is old.)
let turn = 1
const sorts = []

/** Makes a call that changes `who`, or anybody if it is about nobody alone (a command): they are asked for again. */
export function changed(who, call, given) {
  try {
    return call(...given)
  } finally {
    turn++
    const of = typeof who === 'object' && who !== null && Object.getPrototypeOf(who)
    for (const everybody of sorts) {
      if (!of) for (const one of everybody.told) everybody.follow(one, 0)
      else if (everybody.sort === of) everybody.follow(who, 0)
    }
  }
}

/** Flint calls the plugin: whoever is still kept from the last time is asked for anew once somebody wants to know. */
export function begin() {
  turn++
  for (const sort of sorts) {
    sort.end()
    sort.begin()
  }
}
/** The call is over. (Whom nobody keeps is gone with it.) */
export function end() {
  for (const sort of sorts) sort.end()
}

/** What never changes about them, but for the id of a player who left and came back (every plugin hears of that). */
const LASTING = ['id', 'uuid', 'edition']
/** How many who are gone are remembered because the plugin wrote something on them: a mob's land may only be asleep. */
const GONE = 10_000

/** Those of one type, `Player` or `Entity`. */
export class Everybody {
  /**
   * @param sort What they are asked: what they inherit from.
   * @param members The names of what is said of them.
   * @param ask How they are now, or undefined.
   * @param stays Whether everybody is remembered as long as they are here, and not only those that the plugin keeps.
   * @param refuse What to say to whoever sets one of the members.
   */
  constructor({ sort, members, ask, stays, refuse }) {
    // (By their uuids: a player who comes back is the same, with another id.)
    Object.assign(this, { sort, ask, stays, all: new Map(), held: new Map(), told: [], before: [], most: 64 })
    this.said = members.length
    const own = this
    const asked = name => ({
      get() {
        return own.now(this)[name]
      },
      set() {
        throw new Error(refuse(name))
      },
      enumerable: true,
      configurable: true,
    })
    this.asked = Object.fromEntries(members.filter(name => !LASTING.includes(name) && (name !== 'name' || !stays)).map(name => [name, asked(name)]))
    sorts.push(this)
  }

  /** What the server says of somebody, as the one thing that they are. */
  meet(said) {
    const one = this.all.get(said.uuid)?.deref()
    if (!one) {
      Object.setPrototypeOf(said, this.sort)
      this.all.set(said.uuid, new WeakRef(said))
      if (this.stays) this.held.set(said.uuid, said)
      this.told.push(said)
      if (this.all.size > this.most) this.tidy()
      return said
    }
    const known = one[news]
    if (known) {
      one.id = said.id
      known.said = said
      known.turn = turn
      this.heard(one, known)
    } else Object.assign(one, said)
    return one
  }

  heard(one, known) {
    if (known.told) return
    known.told = true
    this.told.push(one)
  }

  /** From here on `one` is asked for whenever somebody wants to know. */
  follow(one, since) {
    if (one[news]) return
    const said = {}
    for (const name in this.asked) said[name] = one[name]
    Object.defineProperties(one, this.asked)
    Object.defineProperty(one, news, { value: { said, turn: since, told: true } })
  }

  now(one) {
    const known = one[news]
    if (known.turn !== turn) {
      known.turn = turn
      this.heard(one, known)
      // (Who is gone stays as they were last.)
      this.ask(one.id)
    }
    return known.said
  }

  end() {
    for (const one of this.told) {
      if (!this.stays && this.isWrittenOn(one)) this.held.set(one.uuid, one)
      if (one[news]) one[news].told = false
      else this.before.push(one.uuid)
    }
    this.told = []
  }
  begin() {
    for (const uuid of this.before) {
      const one = this.all.get(uuid)?.deref()
      if (!one) this.all.delete(uuid)
      else if (!one[news]) this.follow(one, turn - 1)
    }
    this.before = []
  }

  isWrittenOn(one) {
    return Object.keys(one).length > this.said
  }

  /** Forgets whom nobody needs any more. */
  tidy() {
    this.most = Infinity
    const gone = [...this.held].filter(([, one]) => !this.ask(one.id))
    const written = gone.filter(([, one]) => this.isWrittenOn(one)).slice(-GONE)
    for (const [uuid] of gone) this.held.delete(uuid)
    for (const [uuid, one] of written) this.held.set(uuid, one)
    for (const [uuid, one] of this.all) if (!one.deref()) this.all.delete(uuid)
    this.most = Math.max(64, 2 * this.all.size)
  }
}
