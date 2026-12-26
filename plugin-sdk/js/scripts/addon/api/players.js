// Players, and what they see on their screens.
import { server } from '../../../sdk/server.js'
import { capital, full, lacks, list, number, own, place, plus, textOf, times, towards, valid, validates } from './core.js'
import { Entity, adds, kinds } from './entities.js'
import { itemOf, particleOf, soundOf } from './ids.js'
import { Container, slotsOf } from './items.js'
import { colourOf } from './looks.js'
import { dimensionAt } from './world.js'

/** Points from one level to the next, and to a level from none. */
const next = level => (level >= 30 ? 112 + (level - 30) * 9 : level >= 15 ? 37 + (level - 15) * 5 : 7 + level * 2)
const upTo = level => (level > 31 ? 4.5 * level * level - 162.5 * level + 2220 : level > 16 ? 2.5 * level * level - 40.5 * level + 360 : level * level + 6 * level)

const modes = { survival: 'survival', creative: 'creative', adventure: 'adventure', spectator: 'spectator' }
const said = (message, player) => textOf(message, player)

export class Player extends Entity {
  get now() {
    const seen = server.getPlayer(this.flint)
    if (seen?.uuid === this.id) this.seen = { ...seen, kind: 'minecraft:player' }
    return this.seen
  }
  get isThere() {
    return server.getPlayer(this.flint)?.uuid === this.id
  }
  get name() {
    return this.seen.name
  }
  get nameTag() {
    const tag = this.tag
    return tag ?? this.seen.name
  }
  set nameTag(text) {
    const [name, tag] = [this.seen.name, String(text)]
    this.tag = tag === name ? undefined : tag
    if (tag === name) return server.setNameTag(this.flint, undefined)
    const at = tag.indexOf(name)
    server.setNameTag(this.flint, { prefix: at < 0 ? (tag ? `${tag} ` : '') : tag.slice(0, at), suffix: at < 0 ? '' : tag.slice(at + name.length), hidden: tag === '' })
  }

  // ----- how they are -----
  get isSneaking() {
    return this.now.sneaking
  }
  get isSprinting() {
    return server.heldKeys(this.flint)?.sprint ?? false
  }
  get isJumping() {
    return server.heldKeys(this.flint)?.jump ?? false
  }
  get isSwimming() {
    return this.isSprinting && this.isInWater
  }
  get isFlying() {
    return server.getFlight(this.flint)?.flying ?? false
  }
  get isGliding() {
    return /\bFallFlying:\s*1b/.test(this.data())
  }
  get isEmoting() {
    return false
  }
  get level() {
    return this.now.level
  }
  /** How far it is to the next level: 0 to 1. */
  get progress() {
    return Number(/\bXpP:\s*([\d.eE+-]+)/.exec(this.data())?.[1] ?? 0)
  }
  get totalXpNeededForNextLevel() {
    return next(this.level)
  }
  get xpEarnedAtCurrentLevel() {
    return Math.round(this.progress * next(this.level))
  }
  getTotalXp() {
    return upTo(this.level) + this.xpEarnedAtCurrentLevel
  }
  addExperience(amount) {
    if (amount >= 0) server.giveExperience(this.flint, Math.round(amount))
    else {
      // (Less: what is left is told as a level and a part of one.)
      let left = Math.max(0, this.getTotalXp() + Math.round(amount))
      let level = 0
      while (left >= next(level)) left -= next(level++)
      server.setExperience(this.flint, level, left / next(level))
    }
    return this.getTotalXp()
  }
  addLevels(amount) {
    const [level, progress] = [this.level, this.progress]
    server.setExperience(this.flint, Math.max(0, level + Math.round(amount)), level + amount < 0 ? 0 : progress)
    return this.level
  }
  resetLevel() {
    server.setExperience(this.flint, 0, 0)
  }
  getGameMode() {
    const mode = this.now.gameMode
    return own.version > 1 ? capital(mode) : mode
  }
  setGameMode(mode) {
    server.setGameMode(this.flint, modes[String(mode ?? 'survival').toLowerCase()] ?? 'survival')
  }
  isOp() {
    return this.now.opLevel >= 2
  }
  setOp(is) {
    lacks('setOp')
    return is
  }
  get commandPermissionLevel() {
    return [0, 0, 1, 2, 4][this.now.opLevel] ?? 0
  }
  get playerPermissionLevel() {
    return this.now.opLevel >= 2 ? 2 : 1
  }
  get selectedSlotIndex() {
    return server.heldSlot(this.flint) ?? 0
  }
  set selectedSlotIndex(slot) {
    server.setHeldSlot(this.flint, slot)
  }
  get selectedSlot() {
    return this.selectedSlotIndex
  }
  set selectedSlot(slot) {
    this.selectedSlotIndex = slot
  }
  getItemCooldown(category) {
    return Math.max(0, ...inCategory(category).map(item => server.itemCooldown(this.flint, item)))
  }
  startItemCooldown(category, ticks) {
    for (const item of inCategory(category)) server.setItemCooldown(this.flint, item, Math.max(0, Math.round(ticks)))
  }
  getSpawnPoint() {
    const at = server.respawnPoint(this.flint)
    return at && { x: Math.floor(at.x), y: Math.floor(at.y), z: Math.floor(at.z), dimension: dimensionAt(at.dimension) }
  }
  setSpawnPoint(at) {
    server.setRespawnPoint(this.flint, at && place(at.dimension?.flint ?? this.now.location.dimension, plus(at, { x: 0.5, y: 0, z: 0.5 })))
  }

  // ----- what they are told, see and hear -----
  sendMessage(message) {
    server.sendMessage(this.flint, said(message, this))
  }
  get onScreenDisplay() {
    return (this.screen ??= new ScreenDisplay(this))
  }
  get camera() {
    return (this.view ??= new Camera(this))
  }
  playSound(sound, { location, volume = 1, pitch = 1 } = {}) {
    const id = soundOf(String(sound?.id ?? sound))
    const at = location ? place(this.now.location.dimension, location) : this.now.location
    if (id) server.playSoundAs('player', id, at, number(volume, 1), number(pitch, 1), this.flint)
    return { stop: () => id && server.stopSound(this.flint, id) }
  }
  playMusic(track, { volume = 1 } = {}) {
    const id = soundOf(track)
    if (id) server.playSoundAs('music', id, this.now.location, volume, 1, this.flint)
  }
  queueMusic(track, options) {
    this.playMusic(track, options)
  }
  stopMusic() {
    server.stopSound(this.flint, undefined)
  }
  stopSound(sound) {
    server.stopSound(this.flint, sound && soundOf(sound))
  }
  spawnParticle(name, at) {
    particleAt(name, this.now.location.dimension, at, this.flint)
  }

  // ----- their device and what they press -----
  get clientSystemInfo() {
    const client = server.getClient(this.flint)
    const device = client?.device ?? ''
    const platformType = /android|ios|phone|amazon/i.test(device) ? 'Mobile' : /xbox|playstation|nintendo|switch/i.test(device) ? 'Console' : 'Desktop'
    return { platformType, maxRenderDistance: client?.viewDistance ?? 10, memoryTier: 3, locale: server.playerLanguage(this.flint).replace(/_(\w+)$/, (_, land) => `_${land.toUpperCase()}`) }
  }
  get graphicsMode() {
    return 'Fancy'
  }
  get inputInfo() {
    const player = this
    return {
      touchOnlyAffectsHotbar: false,
      get lastInputModeUsed() {
        return { keyboard: 'KeyboardAndMouse', touch: 'Touch', controller: 'Gamepad' }[server.getClient(player.flint)?.controls] ?? 'KeyboardAndMouse'
      },
      getButtonState: button => ((button === 'Jump' ? player.isJumping : player.isSneaking) ? 'Pressed' : 'Released'),
      getMovementVector() {
        const { forward, backward, left, right } = server.heldKeys(player.flint) ?? {}
        const [x, y] = [Number(left ?? 0) - Number(right ?? 0), Number(forward ?? 0) - Number(backward ?? 0)]
        const size = Math.hypot(x, y) || 1
        return { x: x / size, y: y / size }
      },
    }
  }
  get inputPermissions() {
    return (this.mayPress ??= new InputPermissions(this))
  }
  getControlScheme() {
    return 'player_relative'
  }
  setControlScheme() {
    lacks('control schemes')
  }
  get locatorBar() {
    lacks('waypoints')
    return { count: 0, maxCount: 0, addWaypoint() {}, getAllWaypoints: () => [], hasWaypoint: () => false, removeAllWaypoints() {}, removeWaypoint() {} }
  }
  get fogSettings() {
    lacks('fogSettings')
    return new Proxy({}, { get: () => () => undefined })
  }
  getAimAssist() {
    lacks('aim assist')
    return { settings: undefined, set() {} }
  }
  setPropertyOverrideForEntity() {
    lacks('setPropertyOverrideForEntity')
  }
  removePropertyOverrideForEntity() {}
  clearPropertyOverridesForEntity() {}
}
kinds.Player = Player

/** The items that rest together: the add-on's own by their files, the game's by what Bedrock calls it. */
const resting = { ender_pearl: ['minecraft:ender_pearl'], chorusfruit: ['minecraft:chorus_fruit'], goat_horn: ['minecraft:goat_horn'], shield: ['minecraft:shield'], wind_charge: ['minecraft:wind_charge'] }
const inCategory = category => [...(resting[category] ?? []), ...[...own.items].filter(([, all]) => all['minecraft:cooldown']?.category === category).map(([id]) => itemOf(id))]

export function particleAt(name, dimension, at, only) {
  const particle = particleOf(name)
  if (!particle) return lacks(`the particle ${name}`)
  try {
    server.spawnParticle(particle === 'minecraft:dust' ? 'minecraft:dust{color:[1.0,0.0,0.0],scale:1.0}' : particle, place(dimension, at), 1, { x: 0, y: 0, z: 0 }, 0, only)
  } catch {
    lacks(`the particle ${name}`)
  }
}

class InputPermissions {
  constructor(player) {
    this.player = player
    this.off = new Set()
  }
  get movementEnabled() {
    return !this.off.has(2)
  }
  set movementEnabled(is) {
    this.setPermissionCategory(2, is)
  }
  get cameraEnabled() {
    return !this.off.has(1)
  }
  set cameraEnabled(is) {
    this.setPermissionCategory(1, is)
  }
  isPermissionCategoryEnabled(category) {
    return !this.off.has(category)
  }
  setPermissionCategory(category, is) {
    if (is) this.off.delete(category)
    else this.off.add(category)
    // (2 is all moving about, 4 that on the ground.)
    if ([2, 4].includes(category)) server.holdStill(this.player.flint, [2, 4].some(one => this.off.has(one)))
    else if (!is) lacks(`the input permission ${category}`)
  }
}

export class ScreenDisplay {
  constructor(player) {
    this.player = player
  }
  get isThere() {
    return this.player.isThere
  }
  setActionBar(text) {
    server.sendActionBar(this.player.flint, said(text, this.player))
  }
  setTitle(title, { subtitle = '', fadeInDuration = 10, stayDuration = 70, fadeOutDuration = 20 } = {}) {
    this.last = [said(title, this.player), fadeInDuration, stayDuration, fadeOutDuration]
    server.sendTitle(this.player.flint, this.last[0], said(subtitle, this.player), fadeInDuration, stayDuration, fadeOutDuration)
  }
  updateSubtitle(subtitle) {
    const [title, ...times] = this.last ?? ['', 0, 70, 20]
    server.sendTitle(this.player.flint, title, said(subtitle, this.player), ...times)
  }
  getHiddenHudElements() {
    return []
  }
  isForcedHidden() {
    return false
  }
  hideAllExcept() {
    lacks('hiding parts of the screen')
  }
  resetHudElements() {}
  resetHudElementsVisibility() {}
  setHudVisibility(visible) {
    if (visible === 0) lacks('hiding parts of the screen')
  }
}

const eases = { Linear: 'linear', In: 'speed-up', Out: 'slow-down', InOut: 'smooth' }
const easeOf = name => eases[/^(InOut|In|Out|Linear)/.exec(name ?? '')?.[0]] ?? 'smooth'

export class Camera {
  constructor(player) {
    this.player = player
  }
  get isThere() {
    return this.player.isThere
  }
  setCamera(preset, options = {}) {
    if (!/free$/.test(preset)) {
      this.clear()
      if (!/first_person$/.test(preset)) lacks(`the camera ${preset}`)
      return
    }
    const now = server.getCamera(this.player.flint) ?? server.eyeLocation(this.player.flint)
    const at = options.location ?? now
    const target = options.facingLocation ?? options.facingEntity?.getHeadLocation()
    const turn = target ? towards(at, target) : options.rotation ? { yaw: options.rotation.y, pitch: options.rotation.x } : now
    const { easeTime = 0, easeType } = options.easeOptions ?? {}
    // (It stays there until the script says otherwise.)
    server.moveCamera(this.player.flint, [{ at: place(now.dimension, at, turn), ticks: Math.round(easeTime * 20), ease: easeOf(easeType), stay: 1_000_000 }])
  }
  clear() {
    server.releaseCamera(this.player.flint)
  }
  fade({ fadeColor, fadeTime } = {}) {
    const { fadeInTime = 0.5, holdTime = 0.5, fadeOutTime = 0.5 } = fadeTime ?? {}
    server.fadeScreen(this.player.flint, colourOf(fadeColor) ?? 0, ...[fadeInTime, holdTime, fadeOutTime].map(seconds => Math.round(seconds * 20)))
  }
  setFov({ fov, easeOptions } = {}) {
    server.setZoom(this.player.flint, fov ? 70 / Math.min(110, Math.max(10, fov)) : 1, Math.round((easeOptions?.easeTime ?? 0) * 20))
  }
  addShake({ intensity = 1, duration = 1 } = {}) {
    server.shakeCamera(this.player.flint, intensity, Math.round(duration * 20))
  }
  stopShaking() {
    server.shakeCamera(this.player.flint, 0, 0)
  }
  setDefaultCamera() {
    lacks('setDefaultCamera')
  }
  attachToEntity() {
    lacks('attachToEntity')
  }
  /** A way through places, each reached at a part of the time. */
  playAnimation({ controlPoints = [] } = {}, { totalTimeSeconds = 1, animation } = {}) {
    const now = this.player.getHeadLocation()
    const turns = list(animation?.rotationOptions?.rotationOptions ?? animation?.rotationOptions).map(one => one.rotation)
    const ticks = Math.max(1, Math.round((totalTimeSeconds * 20) / Math.max(1, controlPoints.length - 1)))
    server.moveCamera(this.player.flint, controlPoints.map((point, i) => {
      const turn = turns[Math.min(i, turns.length - 1)]
      return { at: place(this.player.now.location.dimension, point ?? now, turn ? { yaw: turn.y, pitch: turn.x } : {}), ticks: i ? ticks : 0, ease: 'linear', stay: 0 }
    }))
  }
}

// ----- components only players have -----

const food = (name, read, write, most) => {
  const id = `minecraft:player.${name}`
  adds(id, player => {
    if (!(player instanceof Player)) return undefined
    return {
      typeId: id, isValid: valid(), entity: player, effectiveMin: 0, effectiveMax: most, defaultValue: most,
      get currentValue() {
        return read(player)
      },
      setCurrentValue(to) {
        write(player, to)
        return true
      },
      resetToDefaultValue: () => write(player, most),
      resetToMaxValue: () => write(player, most),
      resetToMinValue: () => write(player, 0),
    }
  })
}
const inData = (player, name) => Number(new RegExp(`\\b${name}:\\s*([\\d.eE+-]+)`).exec(player.data())?.[1] ?? 0)
food('hunger', player => player.now.food, (player, to) => server.setFood(player.flint, Math.min(20, Math.max(0, Math.round(to)))), 20)
food('saturation', player => inData(player, 'foodSaturationLevel'), () => lacks('setting the saturation'), 20)
food('exhaustion', player => inData(player, 'foodExhaustionLevel'), (player, to) => server.addExhaustion(player.flint, Math.max(0, to - inData(player, 'foodExhaustionLevel'))), 4)
adds('minecraft:ender_inventory', player => {
  if (!(player instanceof Player)) return undefined
  return { typeId: 'minecraft:ender_inventory', isValid: valid(), entity: player, container: new Container(slotsOf(() => server.enderChest(player.flint), (slot, item) => server.setEnderSlot(player.flint, slot, item), 27)) }
})
adds('minecraft:cursor_inventory', player => (player instanceof Player ? { typeId: 'minecraft:cursor_inventory', isValid: valid(), entity: player, item: undefined, clear() {} } : undefined))

export const nameOf = one => (typeof one === 'string' ? one : one instanceof Player ? one.name : one.id)
export const allPlayers = () => server.onlinePlayers()
export { full, times }

validates(Player)
validates(ScreenDisplay)
validates(Camera)
