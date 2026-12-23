// The part of `flint-plugin.d.ts` that is written by hand; the rest is made from flint.wit.

/** A file: its bytes (`import ruby from './ruby.png'`), a text, or an object that becomes JSON. */
export type Bytes = Uint8Array | ArrayBuffer | string | object
/** A player or another entity, or its number. */
export type HasId = number | { id: number }
/** A stack of items, or the id of one: `'minecraft:diamond'`. */
export type ItemLike = string | ItemStackLike

/** Everything the server can be asked. Calls that cannot be done throw an `Error` that says why. */
export const server: Server

export interface CommandCall {
  /** Who runs it. `undefined`: the console, or a command block. */
  player?: Player
  /** The words after the command's name. */
  args: string[]
  /** The name it was called by. */
  command: string
}
export interface Command extends Omit<CommandSpecLike, 'name'> {
  /** Runs it. Returning `false` shows how it is used. */
  run(call: CommandCall & { reply(message: string): void }): boolean | void | Promise<void>
  /** Words that could stand where the last of `args` is; the SDK leaves out those that do not fit. */
  complete?(call: CommandCall): string[] | void
}

export type TagsKind = 'block' | 'item' | 'entity-type' | 'fluid' | 'biome' | 'damage-type'
/** What the plugin adds to the game. It is put together once, when the plugin is built. */
export interface Adds extends Partial<Content> {
  /** Puts blocks, items and other things into tags: the game's or your own. */
  tags?: { kind: TagsKind; tag: string; members: string[] }[]
}

/**
 * A plugin: `export default plugin({ ... })`. What it leaves out of its name, version,
 * description and authors is read from its package.json. Returning `false` from an event stops
 * what is about to happen, where the event can be cancelled; returning nothing lets it.
 */
export interface Plugin extends Partial<Omit<PluginInfoLike, 'authors'>>, Events {
  authors?: string[]
  content?: Adds | (() => Adds)
  /** Commands by their names. */
  commands?: Record<string, Command | Command['run']>
  /** Work for other cores, by its name: `job` has it done, in a copy of the plugin that knows nothing of what this one keeps. */
  jobs?: Record<string, Job>
  /** The server starts, or the plugin is loaded again. If this throws, the plugin does not run. */
  enable?(): void | Promise<void>
  /** The server stops, or the plugin is loaded again: the last chance to save something. */
  disable?(): void
}
/** A piece of work. What it is given and gives back is whatever JSON can say, or bytes. */
export type Job = (input: any, at: { progress(part: unknown): void }) => unknown
/** Gives back what it is given. It is there for editors, which then know what belongs in it. */
export function plugin<T extends Plugin>(is: T & ThisType<T>): T

/** Runs something once, this many ticks (twentieths of a second) from now. Returns the task's number. */
export function after<A extends unknown[]>(ticks: number, run: (...args: A) => unknown, ...args: A): number
/** Runs something again and again, every so many ticks. Returns the task's number. */
export function every<A extends unknown[]>(ticks: number, run: (...args: A) => unknown, ...args: A): number
/** Ends a task of `after` or `every`. */
export function cancel(task: number): void
/** `await sleep(20)` goes on a second later. The game goes on meanwhile, so look players up again. */
export function sleep(ticks: number): Promise<void>

/** Asks which button: its number, from 0. `undefined`: they closed the form or left. */
export function ask(player: HasId, form: { buttons: ButtonForm }): Promise<number | undefined>
/** Asks yes or no. `undefined`: they left. */
export function ask(player: HasId, form: { confirm: ConfirmForm }): Promise<boolean | undefined>
/** Asks for texts, numbers and choices: one value for each field. `undefined`: they closed the form or left. */
export function ask(player: HasId, form: { input: InputForm }): Promise<(string | number | boolean | undefined)[] | undefined>

/** A job that is being done. `stop()` ends it: whoever waits for it gets `undefined`. */
export interface RunningJob<T> extends Promise<T> {
  stop(): void
}
/**
 * Has one of the plugin's `jobs` done on another core, while the game goes on, and waits for what
 * comes out of it. `progress` hears of what the job tells on the way. An `Error` if it fails.
 */
export function job<T = any>(name: string, input?: unknown, progress?: (part: any) => void): RunningJob<T>

/** Looks for the nearest biome or structure of a kind. `undefined`: there is none around. */
export function findPlace(near: BlockPosLike, kind: PlaceKind, what: string): Promise<FoundPlace | undefined>

/** Small things to keep, by name: whatever JSON can say. */
export const storage: {
  get<T = unknown>(key: string): T | undefined
  get<T>(key: string, otherwise: T): T
  set(key: string, value: unknown): void
  delete(key: string): void
  keys(prefix?: string): string[]
}

export type DbLike = string | number | bigint | boolean | null | undefined | Uint8Array
/** The plugin's own database (SQLite). */
export const db: {
  /** Every row a query finds, as an object with its columns. */
  all<T = Record<string, string | number | bigint | null | Uint8Array>>(sql: string, ...values: DbLike[]): T[]
  /** The first row a query finds. */
  get<T = Record<string, string | number | bigint | null | Uint8Array>>(sql: string, ...values: DbLike[]): T | undefined
  /** Changes something; returns how many rows. */
  run(sql: string, ...values: DbLike[]): number
  /** Several statements at once, such as those that make the tables. */
  batch(sql: string): void
}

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
  function setTimeout<A extends unknown[]>(run: (...args: A) => unknown, ms?: number, ...args: A): number
  function setInterval<A extends unknown[]>(run: (...args: A) => unknown, ms?: number, ...args: A): number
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
