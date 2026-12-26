// The scoreboard.
import { server } from '../../../sdk/server.js'
import { own, textOf, validates } from './core.js'

const uuid = /^[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}$/

/** One who has scores: a player, a mob (by its id) or just a name. */
export class ScoreboardIdentity {
  constructor(holder) {
    this.holder = holder
  }
  get id() {
    // (A number that stays the same: scripts only compare it.)
    return [...this.holder].reduce((sum, sign) => (sum * 31 + sign.codePointAt(0)) | 0, 7)
  }
  get type() {
    return uuid.test(this.holder) ? 'Entity' : server.findPlayer(this.holder) ? 'Player' : 'FakePlayer'
  }
  get displayName() {
    return this.holder
  }
  get isThere() {
    return true
  }
  getEntity() {
    return own.entityOf(server.findPlayer(this.holder) ?? (uuid.test(this.holder) ? server.entityByUuid(this.holder) : undefined))
  }
}
const holderOf = one => (typeof one === 'string' ? one : one instanceof ScoreboardIdentity ? one.holder : (one.name ?? one.id))
export const identityOf = entity => new ScoreboardIdentity(holderOf(entity))

export class ScoreboardObjective {
  constructor(id) {
    this.id = id
  }
  get about() {
    return server.objectives().find(one => one.name === this.id)
  }
  get isThere() {
    return this.about !== undefined
  }
  get displayName() {
    return this.about?.display ?? this.id
  }
  getScore(who) {
    return server.score(holderOf(who), this.id)
  }
  setScore(who, score) {
    server.setScore(holderOf(who), this.id, Math.trunc(score))
  }
  addScore(who, by) {
    return server.addScore(holderOf(who), this.id, Math.trunc(by))
  }
  hasParticipant(who) {
    return this.getScore(who) !== undefined
  }
  removeParticipant(who) {
    return server.resetScore(holderOf(who), this.id)
  }
  getParticipants() {
    return server.scores(this.id).map(([holder]) => new ScoreboardIdentity(holder))
  }
  getScores() {
    return server.scores(this.id).map(([holder, score]) => ({ participant: new ScoreboardIdentity(holder), score }))
  }
}

const places = { Sidebar: 'sidebar', List: 'player-list', BelowName: 'below-name' }
const shown = new Map()

export const scoreboard = {
  addObjective(id, display = id) {
    if (server.objectives().some(one => one.name === id)) throw new Error(`there is an objective ${id} already`)
    server.setObjective({ name: id, display: textOf(display), criteria: 'dummy', hearts: false })
    return new ScoreboardObjective(id)
  },
  getObjective: id => (server.objectives().some(one => one.name === id) ? new ScoreboardObjective(id) : undefined),
  getObjectives: () => server.objectives().map(one => new ScoreboardObjective(one.name)),
  removeObjective: one => server.removeObjective(typeof one === 'string' ? one : one.id),
  getParticipants: () => [...new Set(server.objectives().flatMap(one => server.scores(one.name).map(([holder]) => holder)))].map(holder => new ScoreboardIdentity(holder)),
  setObjectiveAtDisplaySlot(slot, { objective, sortOrder }) {
    const before = shown.get(slot)?.objective
    server.showObjective(places[slot], objective.id)
    shown.set(slot, { objective, sortOrder })
    return before
  },
  getObjectiveAtDisplaySlot: slot => shown.get(slot),
  clearObjectiveAtDisplaySlot(slot) {
    const before = shown.get(slot)?.objective
    server.showObjective(places[slot], undefined)
    shown.delete(slot)
    return before
  },
}

validates(ScoreboardIdentity)
validates(ScoreboardObjective)
