// The part of `flint-plugin.d.ts` that is written by hand; the rest is made from flint.wit.

/** A file: its bytes (`import ruby from './ruby.png'`), a text, or an object that becomes JSON. */
export type Bytes = Uint8Array | ArrayBuffer | string | object
/** A player or another entity, or its number. */
export type HasId = number | { id: number }
/** A stack of items, or the id of one: `'minecraft:diamond'`. */
export type ItemLike = string | ItemStackLike
/** Words with colours: a text with `§` codes, or as the game's `/tellraw` has them. What a click does and what the mouse shows are there in messages. */
export type Words = string | ColoredWords | (string | ColoredWords)[]
export interface ColoredWords {
  text: string
  /** Bedrock players see the nearest colour that they have. */
  color?: ColorName | `#${string}`
  bold?: boolean
  italic?: boolean
  underlined?: boolean
  strikethrough?: boolean
  obfuscated?: boolean
  /** What follows, like this one unless it says otherwise. */
  extra?: (string | ColoredWords)[]
  /** `'/trade accept'`, an address, or `{ suggestCommand: '/msg Ada ' }`. */
  click?: string | Click
  click_event?: { action: 'run_command' | 'suggest_command' | 'open_url' | 'copy_to_clipboard'; command?: string; value?: string; url?: string }
  clickEvent?: ColoredWords['click_event']
  hover?: Words
  hover_event?: { action: 'show_text'; value?: Words; contents?: Words }
  hoverEvent?: ColoredWords['hover_event']
}
/** A place in the world is asked these. (`{ ...place }` has only the numbers.) */
interface Place {
  /** How many blocks it is to there. `Infinity` if that is another dimension. */
  distance(to: LocationLike | BlockPosLike | Vec3 | Somewhere): number
}
export interface Location extends Place {
  /** The same place, moved by this much: `player.location.offset(0, 2, 0)`. */
  offset(x: number, y: number, z: number): Location
  offset(by: Vec3): Location
  /** The way its `yaw` and `pitch` look, one block long. */
  direction(): Vec3
  /** The same place, turned to look there. */
  facing(to: LocationLike | BlockPosLike | Vec3 | Somewhere): Location
  /** The block it is in. */
  block(): BlockPos
}
export interface BlockPos extends Place {
  /** The same block, moved by this much: `pos.offset(0, 1, 0)` is the one above it. */
  offset(x: number, y: number, z: number): BlockPos
  offset(by: Vec3): BlockPos
  /** The block next to it that way, or so many blocks that way. */
  next(side: Direction, blocks?: number): BlockPos
  /** The middle of the block. */
  center(): Location
}
/** A place in the world as a list, or whoever is there: a player or an entity is where it was seen. */
export type Somewhere = [x: number, y: number, z: number, dimension?: DimensionLike] | { location: Location }
/** A colour by its name: those of the chat, and the dyes' for what the chat does not have. Leather is as red as red dye. */
export type ColorName =
  | 'black' | 'dark_blue' | 'dark_green' | 'dark_aqua' | 'dark_red' | 'dark_purple' | 'gold' | 'gray' | 'dark_gray' | 'blue' | 'green' | 'aqua' | 'red' | 'light_purple' | 'yellow' | 'white'
  | 'orange' | 'magenta' | 'light_blue' | 'lime' | 'pink' | 'light_gray' | 'cyan' | 'purple' | 'brown'
/** The same where no world belongs to it. */
export type Point = [x: number, y: number, z: number] | { location: Location }

/** Everything the server can be asked. A call that cannot be done throws a `ServerError` that says why. */
export const server: Server
/** Why the server did not do something. */
export class ServerError extends Error {
  /** `gone`: whom or what it was about is not there (any more); `not-loaded`: the land there is not; `not-allowed`: the owner lets no plugin, or not this one, do that. */
  readonly kind: 'gone' | 'not-loaded' | 'not-allowed' | 'other'
}

/**
 * A text whose letters go from one colour to the next: `gradient('Welcome', '#ff0000', '#ffff00')`. (A single colour is a code: `§#ff8800Hello`.
 * Bedrock players see the nearest of the colours they have.)
 */
export function gradient(text: string, ...through: `#${string}`[]): string

export interface CommandCall {
  /** Who runs it. `undefined`: the console, or a command block. */
  player?: Player
  /** The words after the command's name. */
  args: string[]
  /** The name it was called by. */
  command: string
}
/** What a plugin adds by its `id`: then its `name` is what players see. */
export type WithId<Added> = Omit<Added, 'name' | 'displayName'> & { id: string; name?: string }
/** A recipe. One without a `name` is called by what it makes. */
export type Recipe = (Omit<CustomRecipe, 'name'> & { name?: string }) | GameRecipe
/**
 * A recipe as the game's own files have it: `{ type: 'smelting', ingredient: 'ruby_ore', result: 'ruby' }`. What has a `pattern` or
 * `ingredients` needs no `type`.
 */
export interface GameRecipe {
  name?: string
  type?: 'shaped' | 'shapeless' | 'smelting' | 'blasting' | 'smoking' | 'campfire_cooking' | 'stonecutting' | 'smithing' | 'brewing' | `minecraft:${string}`
  pattern?: string[]
  /** The same as `pattern`. */
  shape?: string[]
  key?: Record<string, string>
  /** What goes into it; for a `pattern` the same as `key`. */
  ingredients?: string[] | Record<string, string>
  /** What is cooked or cut. */
  ingredient?: string
  /** The same as `ingredient`. */
  input?: string
  smelting?: string
  blasting?: string
  smoking?: string
  campfire_cooking?: string
  /** A template, what it is put on, and what goes with it. */
  smithing?: string[]
  /** The bottle that is brewed, `'awkward_potion'`, with a `reagent`. */
  brewing?: string
  reagent?: string
  template?: string
  base?: string
  addition?: string
  result?: string | { id: string; count?: number }
  /** The same as `result`. */
  output?: string
  count?: number
  /** How long it takes there: 200 ticks in a furnace, half as long in a blast furnace or smoker, three times on a campfire. */
  cookingtime?: Time
  /** The same as `cookingtime`. */
  time?: Time
  experience?: number
  /** The same as `experience`. */
  xp?: number
}
/**
 * A part of a command: a word of it (`'give'`), or a name with what is to be typed there:
 * `{ to: 'players' }`, `{ count: { whole: [1, 64] } }`, `{ warp: { name: 'places' } }`.
 */
export type Part = string | { name: string; takes: CommandTakesLike } | { [name: string]: CommandTakesLike }
/** A command: what it does (`run`), and what else belongs to it. Functions beside `run` are words behind it (`CommandWords`). */
export interface CommandArg {
  /** What is to be typed: `player`, `whole`, `text`... */
  type?: string
  optional?: boolean
  /** What it is when it is left out. */
  default?: any
  min?: number
  max?: number
  /** One of these words. */
  choices?: string[]
  /** What could stand there, for a `text`: words that players are shown while they type (Java only), others may be typed as well. */
  complete?: string[] | ((call: CommandCall) => Iterable<string | number>)
}
/** A command: what it does (`run`), and what else belongs to it. Functions beside `run` are words behind it (`CommandWords`). */
export interface Command extends Omit<CommandSpecLike, 'name' | 'forms'> {
  /**
   * The ways to write it. Both editions show and complete them, only what fits one of them gets to
   * `run`, and `given` has what was typed. Without them it takes any words, in `args`.
   *
   * As a text: `'give <to:player> [count:1..64]'`. What stands in `[ ]` may be left out. Behind the colon is
   * what is to be typed there: a kind (`player`, `whole`, `block`, `yes-no`, `duration`, `rest`...), the least and the most, or words to choose
   * from (`on|off`).
   */
  forms?: string | Array<string | Part[]>
  /**
   * The same by the names of the parts, one behind the other: `{ to: 'player', amount: '1..1000', reason: 'text?' }`. What ends in a `?` may be
   * left out. `{ amount: { type: 'whole', min: 1, max: 1000, optional: true } }` says it in more words. A `text` at the end takes all that is typed there.
   * A text is read as `forms` is: `'<to:player> [reason...]'`.
   */
  args?: string | Record<string, string | string[] | CommandTakesLike | CommandArg> | Array<string | (CommandArg & { name: string })>
  /**
   * How long each player waits until they can use it again: `'30s'`, `'1d'`. They are told how long that still is. It outlasts a restart, and
   * does not begin when `run` returns `false`, says `refuse(...)` or fails. The console never waits.
   */
  cooldown?: Time
  /**
   * Runs it. A text it returns is the answer; returning `false` shows how it is used;
   * `refuse` says in red why it cannot be done.
   * `given`: what each part of a command with `forms` was given, by its name: a number, a player,
   * a list of players, a place, an item... A part that was not typed is not there. The call has them by these names as well
   * (`run({ player, to, amount })`), and they follow it, without `forms` the words of `args`: `run({ player }, name = 'home')`.
   */
  run?(call: CommandCall & { given: Record<string, any>; reply(message: Words): void; refuse(why: string): void } & Record<string, any>, ...given: any[]): boolean | Words | void | Promise<boolean | Words | void>
  /** Words that could stand where the last of `args` is; the SDK leaves out those that do not fit. */
  complete?(call: CommandCall): string[] | void
}
/**
 * The words behind a command, each a command of its own with all that one can have: `home: { run() {}, set() {}, delete: { forms:
 * '<name>', run() {} } }` is `/home`, `/home set` and `/home delete <name>`. `args` has what follows these words.
 */
export interface CommandWords {
  [word: string]: Command | CommandWords | ((...of: Parameters<NonNullable<Command['run']>>) => boolean | Words | void | Promise<boolean | Words | void>) | CommandSpecLike[keyof CommandSpecLike] | Command['forms']
}

export interface Word {
  /** What stands there, for owners who look for words (`/plugins words`). */
  description?: string
  /**
   * What to put there. `player`: whom the text is about, if anybody; `detail`: what stood behind a
   * colon (`{bank.richest:3}`), mostly nothing. Returning nothing: there is nothing to say.
   */
  say(player: Player | undefined, detail: string): string | number | void
}

/** What a setting takes, and what it is until the owner changes it. */
export type PluginSettingTakes =
  | { toggle: boolean }
  /** Without a point. */
  | { whole: number; least?: number; most?: number }
  | { number: number; least?: number; most?: number }
  | { text: string }
  /** A password, a token: a text that neither the game nor the log shows. It is empty at first. */
  | { secret: true }
  /** One of these words; the first, unless `initial` says another. */
  | { choice: string[]; initial?: string }
  /** `'30s'`, `'10m'`, `'1h 30m'`, `'7d'`, or a number of ticks (20 a second). It is read as ticks. */
  | { time: string | number }
  | { texts: string[] }
  /** Names with a number each: prices of items. */
  | { numbers: Record<string, number> }
  /** Names with a text each: servers and their addresses. */
  | { words: Record<string, string> }
/** The same as others write it. */
export type PluginSettingAsOthers = {
  type?: 'boolean' | 'integer' | 'number' | 'string' | 'password' | 'enum' | 'duration' | 'list'
  default?: boolean | number | string | string[]
  min?: number
  max?: number
  options?: string[]
  description?: string
}
/** Names with a number each, such as a place, or with a text each say what they are without `numbers` and `words`. */
export type PluginSettingNames<Of> = Record<string, Of> & {
  [own in 'about' | 'toggle' | 'whole' | 'number' | 'text' | 'secret' | 'choice' | 'time' | 'texts' | 'numbers' | 'words' | 'least' | 'most' | 'initial' | 'default']?: never
}
export type PluginSetting = PluginSettingTakes & {
  /** What it is for, in a sentence to the owner. What may be put there is told by itself. */
  about?: string
}

export type TagsKind = 'block' | 'item' | 'entity-type' | 'fluid' | 'biome' | 'damage-type' | 'structure'
/** What the plugin adds to the game. It is put together once, when the plugin is built. */
export interface Adds extends Partial<Content> {
  /** Puts blocks, items and other things into tags: the game's or your own. */
  tags?: { kind: TagsKind; tag: string; members: string[] }[] | { [kind in TagsKind]?: Record<string, string[] | string> }
}

/**
 * A plugin: `export default plugin({ ... })`. What it leaves out of its name, version,
 * description and authors is read from its package.json. Returning `false` from an event stops
 * what is about to happen, where the event can be cancelled; returning nothing lets it.
 */
export interface Plugin extends Partial<Omit<PluginInfoLike, 'authors' | 'settings'>>, Events {
  authors?: string[]
  content?: Adds | (() => Adds)
  /** Commands by their names. One that always says the same can be just the text. */
  commands?: Record<string, Command | (Command & CommandWords) | NonNullable<Command['run']> | string>
  /**
   * Rights that the server's owner can give and take (`/perm`): `{ 'gems.give': { description: 'Give gems away', default: 'op' } }`.
   * They begin with the plugin's id. One that only stands at a command (`permission`) need not be here.
   */
  permissions?: Record<string, string | PermissionLike> | string[]
  /**
   * Words that anybody's texts can hold in braces, by what stands behind the plugin's id and a dot:
   * in a plugin `bank`, `words: { balance: player => coins(player) }` is what `{bank.balance}`
   * stands for. (`fillIn` puts them into a text.)
   */
  words?: Record<string, Word | Word['say']>
  /**
   * People who are no players, and stand somewhere as long as the plugin runs:
   * `{ keeper: { at: [10, 64, 3], name: 'Otto', skin: 'Notch', watches: 8, onClick(player) { ... } } }`. The world does not
   * keep them, so none is left behind and none stands there twice.
   */
  npcs?: Record<string, StandingNpc>
  /**
   * Texts that float somewhere as long as the plugin runs: `{ welcome: { at: [0, 66, 0], text: ['§6Welcome', 'to my server'] } }`.
   * With a function for a `text` it is asked again and again, `every: '10s'` or what else is said there.
   */
  holograms?: Record<string, Hologram>
  /**
   * What the server's owner can set, by its name: `{ welcome: { toggle: true, about: 'Greet players who join.' } }`.
   * `'prices.sword'` is `sword` in the table `[prices]` of the file. Flint writes `plugins/<id>/config.toml`,
   * checks what is put there, and lets operators change it in the game (`/plugins settings <id>`). The
   * plugin reads them from `settings`.
   *
   * `true`, `5`, `0.5` and `'Hello'` are short for a toggle, a whole number, a number and a text.
   */
  settings?: Record<string, PluginSetting | PluginSettingAsOthers | boolean | number | string | string[] | PluginSettingNames<number> | PluginSettingNames<string>>
  /** What is in the `storage` at first, as long as nothing else is there: `storage: { wins: {} }`. */
  storage?: Record<string, unknown>
  /** Work for other cores, by its name: `job` has it done, in a copy of the plugin that knows nothing of what this one keeps. */
  jobs?: Record<string, Job>
  /**
   * Makes the chunks of worlds whose land is the plugin's own (`server.createWorld` with
   * `ground: { own: { land: 'maze' } }`): a function for each land by its name, or one for all.
   * Several copies of the plugin do it on other cores, and the game is not there. A chunk has to
   * be the same whenever it is made.
   */
  land?: Record<string, (chunk: LandChunk) => void> | ((chunk: LandChunk) => void)
  /** The server starts, or the plugin is loaded again. If this throws, the plugin does not run. */
  enable?(): void | Promise<void>
  /** The same as `enable`. */
  onEnable?(): void | Promise<void>
  /** The server stops, or the plugin is loaded again: the last chance to save something. */
  disable?(): void
  /** The same as `disable`. */
  onDisable?(): void
}
export interface PermissionLike {
  description?: string
  /** Who has it when the owner said nothing about it: `'everyone'`, operators (`'op'`), or an operator level. Without this: operators. */
  default?: 'everyone' | 'op' | boolean | number
}
/** A piece of work. What it is given and gives back is whatever JSON can say, or bytes. */
export type Job = (input: any, at: { progress(part: unknown): void }) => unknown
/**
 * A chunk of a world whose land the plugin makes. Blocks go by their place in the world; what lies
 * in another chunk is left out, so a tower at the edge can be built by each of the chunks it
 * stands in, whole. A block is written as `setBlock` takes it.
 */
export interface LandChunk {
  /** The world's id, and which land it is to be. */
  readonly world: string
  readonly land: string
  readonly seed: bigint
  /** Which chunk: its blocks begin at 16 times this. */
  readonly x: number
  readonly z: number
  /** The lowest y, and how many blocks there are from there up. */
  readonly minY: number
  readonly height: number
  /** The [x, z] of all its 256 columns, in the world. */
  columns(): Iterable<[x: number, z: number]>
  /** Dice for this chunk, which fall the same way whenever it is made. Another `salt` for other things. */
  dice(salt?: number): Dice
  set(x: number, y: number, z: number, block: string): void
  /** A column from one y to another, both included: `chunk.fill(x, z, -Infinity, 60, 'stone')`. */
  fill(x: number, z: number, low: number, high: number, block: string): void
  /** A box from one corner to the other, both included. */
  fillBox(from: [x: number, y: number, z: number], to: [x: number, y: number, z: number], block: string): void
  /** What was put there. `undefined`: it is in another chunk. */
  get(x: number, y: number, z: number): string | undefined
  /** The highest block of a column that is not air. */
  top(x: number, z: number): number | undefined
  /** What is in a block that was put there: `{ LootTable: 'minecraft:chests/simple_dungeon' }`. */
  contents(x: number, y: number, z: number, data: string | object): void
  /** The biome of a column, by its place in the world's `biomes`; `biomeAt` for one height alone. */
  biome(x: number, z: number, biome: number): void
  biomeAt(x: number, y: number, z: number, biome: number): void
  /** Has the game put the ground on all `stone` that belongs to the biome: grass, earth, sand, bedrock. */
  dress(): void
}
/** Numbers between -1 and 1 that change smoothly from place to place: for hills and caves. */
export class Noise {
  /** Each next octave is twice as fine and counts half as much: 1 is round hills, 5 rough ones. */
  constructor(seed: number | bigint, octaves?: number)
  at(x: number, z: number): number
  at3(x: number, y: number, z: number): number
}
/** Dice that fall the same way each time they are thrown in the same place of the same world. */
export class Dice {
  constructor(seed: number | bigint, x: number, z: number, salt?: number)
  /** Any whole number up to 4294967295. */
  throw(): number
  /** From 0 to below `n`. */
  below(n: number): number
  /** From one number to another, both included. */
  between(low: number, high: number): number
  /** True this often: 0.25 is one time in four. */
  chance(often: number): boolean
  pick<T>(of: readonly T[]): T
}
/**
 * Blocks to read from the world, to change and to put (back) into it, thousands at a time. Places are
 * counted from its own corner with the smallest x, y and z. An empty name is no block at all: what
 * the world has there stays. A million blocks (1,048,576) go at a time.
 */
export class Area implements BlockArea {
  /** An area in which no block is said yet. */
  constructor(width: number, height: number, depth: number)
  /** All the blocks from one corner to the other, with what is in the chests there. */
  static read(from: BlockPosLike, to: BlockPosLike): Area
  /** The blocks of a building (`server.readBuilding(file).area`), to look at and to change. */
  static of(area: BlockAreaLike): Area
  readonly width: number
  readonly height: number
  readonly depth: number
  palette: string[]
  /** The place in `palette` of every block, by `x + z * width + y * width * depth`. */
  blocks: Uint16Array
  data: [place: number, snbt: string][]
  /** The same once more, to change it and keep the first. */
  copy(): Area
  get(x: number, y: number, z: number): string
  set(x: number, y: number, z: number, block: string): void
  /** The number a block has in it, for `fillWith`: a number is put down faster than a name. */
  kind(block: string): number
  /** Says every block anew: `block` gets the number of the one that is there and gives the new one's. */
  fillWith(block: (x: number, y: number, z: number, now: number) => number): void
  fill(block: string): void
  /** Puts another block in the place of some; how many there were. */
  replace(old: string, block: string): number
  /** How many there are of each block, the most first. */
  count(): [block: string, count: number][]
  /** What a chest holds, a sign says and the like, as SNBT. */
  dataAt(x: number, y: number, z: number): string | undefined
  setData(x: number, y: number, z: number, data: string): void
  /** A piece of it, by its corner with the smallest x, y and z and its size: `area.part([0, 0, 0], [16, 4, 16])`. */
  part(corner: [x: number, y: number, z: number], size: [width: number, height: number, depth: number]): Area
  /** Puts it into the world, its corner with the smallest x, y and z at `at`; how many blocks changed. */
  place(at: BlockPosLike, how?: Partial<AreaPlacing>): number
}
/**
 * A large building in parts to put down over several ticks, so that the game goes on smoothly: each for
 * `server.placeBuilding(at, what, how)` with the same `how`, in this order. The last ones hold what lives in
 * it, which needs its walls.
 */
export function buildingParts(at: BlockPosLike, what: BuildingLike, how?: Partial<AreaPlacing>): { at: BlockPosLike; what: { area: Area; entities: BuildingEntity[] } }[]
/** Gives back what it is given. It is there for editors, which then know what belongs in it. */
export function plugin<T extends Plugin>(is: T & ThisType<T>): T

/** A number of ticks (twentieths of a second), or `'30s'`, `'10m'`, `'1h 30m'`. */
export type Time = number | string
/** The number of a task, which can be cancelled. */
export type Task = number & { cancel(): void }
/** Runs something once, this long from now. `cancel(task)` or `task.cancel()` ends it. */
export function after<A extends unknown[]>(time: Time, run: (...args: A) => unknown, ...args: A): Task
/** Runs something again and again, every so often. `cancel(task)` or `task.cancel()` ends it. */
export function every<A extends unknown[]>(time: Time, run: (...args: A) => unknown, ...args: A): Task
/** Ends a task of `after` or `every`. */
export function cancel(task: number): void
/** `await sleep(20)` goes on a second later. The game goes on meanwhile, so look players up again. */
export function sleep(time: Time): Promise<void>

/**
 * Fills in the words a text holds in braces: `Hello {player}, you have {bank.balance}!`. They are the
 * game's (`/plugins words` lists them), other plugins' and this one's own; one nobody knows stays as it is,
 * and `{word|otherwise}` says what to put there if there is nothing to say. `about`: the player the text is
 * about, if any. Only for texts of owners and plugins, never for what a player typed.
 */
export function fillIn(text: string, about?: Player | number | null): string

/**
 * What the plugin's settings are now, by the names that `settings` of the plugin object gives them:
 * `if (settings.welcome) ...`, `settings['homes.most']`. Ask whenever it matters: what the owner changes
 * counts at once. `settings.welcome = false` changes one, in the owner's file, too, and throws if it
 * cannot be that. (They are there from `enable` on, also in jobs and where land is made.)
 */
export const settings: Record<string, any>

/** The buttons of a form that `ask` shows: each can say what it does, `{ text: 'Home', onClick: ({ player }) => goHome(player) }`. */
export type AskedButtons = (NonNullable<ButtonForm['buttons']>[number] | (Exclude<NonNullable<ButtonForm['buttons']>[number], string> & { onClick?: (answer: { player: Player; button: number }) => unknown }))[]
export type AskedForm = Omit<ButtonForm, 'buttons'> & { buttons: AskedButtons }
/** Asks which button: its number, from 0, after its `onClick`. `undefined`: they closed the form or left. */
export function ask(player: HasId, form: { buttons: AskedForm } | AskedForm): Promise<number | undefined>
/** Asks yes or no. `undefined`: they left. */
export function ask(player: HasId, form: { confirm: ConfirmForm } | ConfirmForm): Promise<boolean | undefined>
/** The same with no more than a question: `await ask(player, 'Sure?')`. */
export function ask(player: HasId, title: string, more?: Omit<ConfirmForm, 'title'>): Promise<boolean | undefined>
/** Which button, with no more than a question: `await ask(player, 'Where to?', ['Home', 'Spawn'])`. */
export function ask(player: HasId, title: string, buttons: AskedButtons | Omit<AskedForm, 'title'>): Promise<number | undefined>
/** Asks for texts, numbers and choices: one value for each field. `undefined`: they closed the form or left. */
export function ask(player: HasId, form: { input: InputForm } | InputForm): Promise<(string | number | boolean | undefined)[] | undefined>

export interface Player {
  /** Asks them which button: its number, from 0, after its `onClick`. `undefined`: they closed the form or left. */
  ask(form: { buttons: AskedForm } | AskedForm): Promise<number | undefined>
  /** Asks yes or no. `undefined`: they left. */
  ask(form: { confirm: ConfirmForm } | ConfirmForm): Promise<boolean | undefined>
  /** The same with no more than a question: `await player.ask('Sure?')`. */
  ask(title: string, more?: Omit<ConfirmForm, 'title'>): Promise<boolean | undefined>
  /** Which button, with no more than a question: `await player.ask('Where to?', ['Home', 'Spawn'])`. */
  ask(title: string, buttons: AskedButtons | Omit<AskedForm, 'title'>): Promise<number | undefined>
  /** Asks for texts, numbers and choices: one value for each field. `undefined`: they closed the form or left. */
  ask(form: { input: InputForm } | InputForm): Promise<(string | number | boolean | undefined)[] | undefined>
  /** Shows them an item menu: see `openMenu`. */
  openMenu(menu: Omit<ItemMenu, 'items'> & { onClick?: OnClick; onClose?: (gone: { player: Player; items: MenuItem[]; menu: OpenMenu }) => unknown; items?: MenuItems }): OpenMenu
  openMenu(title: string, items: MenuItems, onClick?: OnClick): OpenMenu
  /** Takes everything they have, what they wear too. */
  clearInventory(): void
  /**
   * What they look at, up to `range` blocks away: a block or an entity, whichever is nearer.
   *
   * @default range 5 (a player reaches 4.5)
   */
  lookingAt(range?: number): RayHit | undefined
  /** The block they look at, through whoever stands in between: `player.targetBlock(20)?.pos`. */
  targetBlock(range?: number): RayBlock | undefined
  /** The player, mob or whatever else they look at, unless a block is in the way. */
  targetEntity(range?: number): Entity | undefined
}

/** One of a plugin's `npcs`. */
export type StandingNpc = NpcLike & {
  /** Where they stand, and the way they look: `{ x: 10, y: 64, z: 3, yaw: 90 }`. */
  at: LocationLike | Somewhere
  /** What is in their hand: `'diamond_sword'`. */
  holds?: ItemStackLike | string
  /** What they wear and hold: `{ head: 'golden_helmet' }`. */
  equipment?: Partial<Record<EquipmentSlot | 'hand' | 'offHand', ItemStackLike | string>>
  /** Somebody clicks them. */
  onClick?: (player: Player, npc: Entity) => unknown
  /** Somebody hits them. */
  onHit?: (player: Player, npc: Entity) => unknown
  /** They are there: when the plugin starts, and whenever their place comes into play again. */
  onSpawn?: (npc: Entity) => unknown
}
/** One of a plugin's `holograms`. What else a `text_display` can be said to be can stand there as well: `{ scale: 2, see_through: true }`. */
export interface Hologram {
  at: LocationLike | Somewhere
  text: string | string[] | (() => string | string[])
  /** How often a function is asked for the text: `'10s'`. @default 5s */
  every?: Time
  onSpawn?: (text: Entity) => unknown
  [more: string]: unknown
}

/** An item menu on a player's screen, whose clicks somebody waits for: see `openMenu`. */
export interface OpenMenu {
  /** What `onMenuTake` and `onMenuChange` know it by. */
  readonly number: number
  /** What is in its open slots, or was as it went from the screen. */
  readonly items: MenuItem[]
  /**
   * The next click. `undefined`: the menu is gone from the screen, because they closed it or left, another
   * took its place, or of `close()`. Clicks that nobody waits for yet are kept.
   */
  click(): Promise<SlotClick | undefined>
  /** Every click until the menu is gone: `for await (const { slot } of shop) ...`. */
  [Symbol.asyncIterator](): AsyncIterator<SlotClick, void>
  /**
   * Puts something else into a slot, with what a click on it does, or empties it (`undefined`). The menu stays open. Once it is
   * gone, nothing happens.
   */
  setItem(slot: number, item: Clickable | undefined, more?: (Omit<ItemStackLike, 'id'> & { onClick?: OnClick }) | OnClick | number): void
  /** Another title, for the next page: `setMenuTitle` has the rest. */
  setTitle(title: string, pictures?: string[]): void
  /** Takes it from the screen. */
  close(): void
}
export interface SlotClick {
  slot: number
  click: MenuClick
}
/** What lies in a slot, and what a click on it does. */
export type Clickable = ItemLike | (Exclude<ItemLike, string> & { onClick?: OnClick })
type OnClick = (click: SlotClick & {
  /** Who clicked. */
  player: Player
  /** What the menu shows there. */
  item: ItemStack | undefined
  menu: OpenMenu
}) => unknown
/**
 * Shows an item menu. An item's `onClick` does what a click on it does, the menu's own all others:
 * `openMenu(player, { title: 'Shop', items: { 4: { id: 'bread', onClick: () => sell(player, 'bread') } } })`. The items can be
 * a list as well: they lie in a row, but for those that say their `slot`. A menu without an `onClick` keeps its clicks for
 * whoever waits for them. `onClose` hears that it is gone from the screen.
 */
export function openMenu(
  player: HasId,
  menu: Omit<ItemMenu, 'items'> & { onClick?: OnClick; onClose?: (gone: { player: Player; items: MenuItem[]; menu: OpenMenu }) => unknown; items?: MenuItems },
): OpenMenu
/** The same with no more than a title and what is in it: `openMenu(player, 'Shop', ['bread', 'apple'], ({ slot }) => sell(slot))`. */
export function openMenu(player: HasId, title: string, items: MenuItems, onClick?: OnClick): OpenMenu
/** What a menu shows: a list, or by the slots. */
export type MenuItems = (Clickable | (Exclude<Clickable, string> & { slot?: number }) | { slot?: number; item: Clickable; onClick?: OnClick } | undefined)[] | Record<number, Clickable>

/** A job that is being done. `stop()` ends it: whoever waits for it gets `undefined`. */
export interface RunningJob<T> extends Promise<T> {
  stop(): void
}
/**
 * Has one of the plugin's `jobs` done on another core, while the game goes on, and waits for what
 * comes out of it. `progress` hears of what the job tells on the way. An `Error` if it fails.
 */
export function job<T = any>(name: string, input?: unknown, progress?: (part: any) => void): RunningJob<T>

/**
 * The id of a dimension: `minecraft:the_nether`, `mypack:moon`. This is what to write down and to compare. Wherever a
 * dimension belongs, its id does as well: `server.block({ dimension: 'mypack:moon', x: 1, y: 64, z: 3 })`.
 */
export function dimensionId(dimension: DimensionLike): string

/** Looks for the nearest biome or structure of a kind. `undefined`: there is none around. */
export function findPlace(near: BlockPosLike, kind: PlaceKind, what: string): Promise<FoundPlace | undefined>

/**
 * Brings the land from one corner to the other where nobody is near, made anew if need be, and waits until it is there: before,
 * nothing can be built in it. `await whenLoaded(from, to)`, then `server.setBlock(...)`. It stays there and runs until the plugin
 * stops, 1,024 chunks at most, or until `server.releaseChunks(chunks)` with what this gave.
 */
export function whenLoaded(from: BlockPosLike, to?: BlockPosLike): Promise<ChunkPos[]>

/**
 * A TCP line. Whoever reads waits until enough has come, and gets `undefined` when the line is over
 * before that.
 */
export interface TcpLine {
  /** Who called, or the host that was called. */
  readonly address: string
  readonly port: number
  /** Why the line is over, `''` when somebody hung up; `undefined` as long as it is not. */
  readonly closed: string | undefined
  /** At most 1 MiB at a time. */
  send(data: string | Uint8Array): void
  /** Hangs up once what was sent is out. */
  close(): void
  /** What has come by now, or as soon as something has. */
  read(): Promise<Uint8Array | undefined>
  /** So many bytes, once they are all there. */
  read(count: number): Promise<Uint8Array | undefined>
  /** The next line of text, without its end. */
  readLine(): Promise<string | undefined>
}

/** TCP lines, for protocols of a plugin's own, where the server's owner allows them in flint.toml. */
export const tcp: {
  /** Calls a service and waits until the line is through. An `Error` if it does not come about. */
  connect(host: string, port: number, options?: { tls?: boolean }): Promise<TcpLine>
  /** Listens on a port of the server's machine: `called` gets a line for everybody who calls. */
  listen(port: number, called: (line: TcpLine) => unknown): void
  stopListening(port: number): void
}

/** Small things to keep, by name: whatever JSON can say. */
export const storage: {
  get<T = unknown>(key: string): T | undefined
  get<T>(key: string, otherwise: T): T
  set(key: string, value: unknown): void
  has(key: string): boolean
  delete(key: string): void
  keys(prefix?: string): string[]
  /**
   * A table that keeps itself, for the top of a file. What you change in it is there after a restart, without saving anything:
   * `const homes = storage.table('homes', {})`, and then `homes[player.uuid].cave = player.location`. It is used like any object:
   * `delete homes[uuid]`, `uuid in homes`, `Object.entries(homes)`.
   *
   * `fresh` is what a row is that is not there yet (`0`, `{ coins: 0 }`, or a function that makes it of its key); without it such a
   * row is `undefined`. What you put in is copied: numbers, texts, `true` and `false`, lists, objects and places.
   */
  table<T = any>(name: string, fresh?: T | ((key: string) => T)): { [key: string]: T }
  /** One thing by its name, which keeps itself like the row of a table: `storage.wins ??= {}`, and then `storage.wins[player.uuid] = 1`. */
  [name: string]: any
}

export type DbLike = string | number | bigint | boolean | null | undefined | Uint8Array
/** The plugin's own database (SQLite). */
/** What belongs to the `?` of a statement: one by one or as a list, or an object for places with names (`:owner`). */
export type DbValues = DbLike[] | [DbLike[]] | [{ [name: string]: DbLike }]
export const db: {
  /** Every row a query finds, as an object with its columns. */
  all<T = Record<string, string | number | bigint | null | Uint8Array>>(sql: string, ...values: DbValues): T[]
  /** The first row a query finds. */
  get<T = Record<string, string | number | bigint | null | Uint8Array>>(sql: string, ...values: DbValues): T | undefined
  /** Changes something; returns how many rows. */
  run(sql: string, ...values: DbValues): number
  /** Several statements at once, such as those that make the tables. */
  batch(sql: string): void
}

/** The game's data, wherever it can be said: `{ NoAI: true }`, `{ custom_data: { door: 3 } }`. */
export type GameData = { [name: string]: unknown }

/** The data of an entity: `{ name: 'Boss', health: 200, noAi: true }`. All of [Java's names](https://minecraft.wiki/w/Entity_format) are right as well. */
export type EntityData = GameData & {
  /** What stands above it, with colours if wanted: `'§cBoss'`. */
  name?: string
  /** Whether the name is seen from afar, and not only by who looks at it. */
  nameVisible?: boolean
  /** More than such a mob can have? Then it can have as much from now on. */
  health?: number
  maxHealth?: number
  /** How many times its size. */
  scale?: number
  baby?: boolean
  /** It stands there and does nothing. */
  noAi?: boolean
  silent?: boolean
  glowing?: boolean
  invulnerable?: boolean
  noGravity?: boolean
  /** It stays when nobody is near. */
  persistent?: boolean
  velocity?: Vec3
  /** What it wears and holds: `{ hand: 'iron_sword', helmet: 'golden_helmet' }`. */
  equipment?: { [slot: string]: string | GameData }
  tags?: string[]
}
/** What the game's data says, such as the text of `server.entityData(mob)`: objects, lists, texts and numbers (`true` is 1). */
export function snbt(text: string): any
/**
 * What a plugin keeps on an item: what it was given as `components: { custom_data: { door: 3 } }`. An object without
 * anything if there is nothing, or no item.
 */
export function itemData(item: { components?: string } | undefined): { [name: string]: any }

/** The UTF-8 bytes of a text, and the text that such bytes are. */
export function utf8(text: string): Uint8Array
export function text(bytes: Uint8Array): string

export interface FetchedHeaders extends Iterable<[string, string]> {
  get(name: string): string | null
  has(name: string): boolean
  entries(): IterableIterator<[string, string]>
  forEach(run: (value: string, name: string) => void): void
}
export interface Fetched {
  url: string
  status: number
  /** The status is one of 200 to 299. */
  ok: boolean
  headers: FetchedHeaders
  text(): Promise<string>
  json(): Promise<any>
  bytes(): Promise<Uint8Array>
  arrayBuffer(): Promise<ArrayBuffer>
}
export interface FetchOptions {
  method?: string
  headers?: Record<string, string> | [string, string][]
  /** An object is sent as JSON. */
  body?: Bytes
  timeoutMs?: number
}

declare global {
  /** Written to the server's log, with the plugin's id. */
  const console: Record<'log' | 'info' | 'debug' | 'trace' | 'warn' | 'error', (...values: unknown[]) => void>
  /** A web request, to hosts the server's owner allows this plugin in flint.toml. */
  function fetch(url: string, options?: FetchOptions): Promise<Fetched>
  /** A web socket, to hosts the server's owner allows. Bytes come as a `Uint8Array`. */
  class WebSocket {
    static readonly CONNECTING: 0
    static readonly OPEN: 1
    static readonly CLOSING: 2
    static readonly CLOSED: 3
    constructor(url: string, options?: { headers?: Record<string, string> | [string, string][] })
    readonly url: string
    readonly readyState: 0 | 1 | 2 | 3
    onopen: ((event: { target: WebSocket; type: 'open' }) => unknown) | null
    onmessage: ((event: { target: WebSocket; type: 'message'; data: string | Uint8Array }) => unknown) | null
    /** It broke off or never came about; `onclose` comes after it. */
    onerror: ((event: { target: WebSocket; type: 'error'; message: string }) => unknown) | null
    onclose: ((event: { target: WebSocket; type: 'close'; code: number; reason: string; wasClean: boolean }) => unknown) | null
    send(data: string | Uint8Array): void
    close(code?: number, reason?: string): void
    addEventListener(type: 'open' | 'message' | 'error' | 'close', run: (event: any) => unknown): void
    removeEventListener(type: 'open' | 'message' | 'error' | 'close', run: (event: any) => unknown): void
  }
  function setTimeout<A extends unknown[]>(run: (...args: A) => unknown, ms?: number | string, ...args: A): number
  /** Again and again, every so many milliseconds, or every `'5m'`. */
  function setInterval<A extends unknown[]>(run: (...args: A) => unknown, ms?: number | string, ...args: A): number
  function clearTimeout(task: number | undefined): void
  function clearInterval(task: number | undefined): void
  function queueMicrotask(run: () => void): void
  class TextEncoder {
    encode(text?: string): Uint8Array
  }
  class TextDecoder {
    decode(bytes?: ArrayBuffer | ArrayBufferView): string
  }
}
