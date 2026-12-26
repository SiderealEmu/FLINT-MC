// The files of a Bedrock add-on: which packs are in it, their JSON, texts and pictures.
import * as host from 'flint:script/source'
import { text as textOf } from '../../sdk/text.js'

/** What Bedrock draws where there is no picture. */
export const missing = () => {
  const pixels = Uint8Array.from({ length: 16 * 16 * 4 }, (_, i) => {
    const pink = (i >> 2) % 16 < 8 === i >> 6 < 8
    return [pink ? 248 : 0, 0, pink ? 248 : 0, 255][i % 4]
  })
  return host.png(16, 16, pixels)
}

const string = '"(?:[^"\\\\]|\\\\[^])*"'
const comments = new RegExp(`${string}|//[^\\n]*|/\\*[^]*?\\*/`, 'g')
const commas = new RegExp(`${string}|,(?=\\s*[}\\]])`, 'g')
const breaks = /[\n\r\t]/g

/** JSON as Bedrock reads it: with comments, and commas before a closing bracket. */
export function looseJson(text) {
  text = text.replace(/^\uFEFF/, '')
  try {
    return JSON.parse(text)
  } catch {
    const plain = text.replace(comments, part => (part[0] === '"' ? part : ' ')).replace(commas, part => (part[0] === '"' ? part.replace(breaks, ' ') : ''))
    return JSON.parse(plain)
  }
}

/** One pack of an add-on: `behaviour`, `resources` or both, and the folder it is in. */
class Pack {
  constructor(folder, manifest, files) {
    this.folder = folder
    this.manifest = manifest
    this.files = files
    const kinds = (manifest.modules ?? []).map(module => module.type)
    this.behaviour = kinds.includes('data') || kinds.includes('script') || kinds.includes('javascript')
    this.resources = kinds.includes('resources')
    this.script = manifest.modules?.find(module => module.type === 'script' || module.type === 'javascript')?.entry
  }

  /** The paths of the files below a folder of the pack that end so, from the pack's own folder. */
  below(folder, ending = '.json') {
    return this.files.filter(file => file.startsWith(`${folder}/`) && file.toLowerCase().endsWith(ending))
  }
}

export class Addon {
  constructor(files) {
    /** What was left out and why, once each. */
    this.notes = new Set()
    this.id = host.name()
    this.known = new Set(files)
    const manifests = files.filter(file => /(^|\/)manifest\.json$/.test(file)).map(file => file.slice(0, -'manifest.json'.length))
    // (Not one that is in the folder of another: an example, a backup.)
    const folders = manifests.filter(folder => !manifests.some(other => other !== folder && folder.startsWith(other)))
    this.packs = folders.flatMap(folder => {
      const manifest = this.json(`${folder}manifest.json`)
      return manifest ? [new Pack(folder, manifest, files.filter(file => file.startsWith(folder)).map(file => file.slice(folder.length)))] : []
    })
    this.behaviours = this.packs.filter(pack => pack.behaviour)
    this.resources = this.packs.filter(pack => pack.resources)
  }

  note(text) {
    this.notes.add(text)
  }

  /** Does something with one thing of the add-on: if that fails, this one is left out. */
  try(what, make) {
    try {
      return make()
    } catch (error) {
      this.note(`${what} is left out: ${error.message ?? error}`)
      return undefined
    }
  }

  json(path) {
    return this.try(path, () => looseJson(textOf(host.read(path))))
  }

  text(path) {
    return textOf(host.read(path)).replace(/^\uFEFF/, '')
  }

  /** `[path, what is in it]` of all JSON files below a folder of all packs of a kind. */
  all(packs, folder) {
    return packs.flatMap(pack =>
      pack.below(folder).flatMap(file => {
        const found = this.json(pack.folder + file)
        return found && typeof found === 'object' ? [[file, found]] : []
      }),
    )
  }

  /** Something that every resource pack has one file of, such as `textures/item_texture.json`. */
  merged(path, pick = found => found) {
    const all = this.resources.flatMap(({ folder }) => (this.known.has(folder + path) ? [this.json(folder + path)] : []))
    return Object.assign({}, ...all.filter(Boolean).map(pick))
  }

  /** The path of a file of a resource pack that is named without its ending. */
  fileOf(path, endings) {
    const plain = path.replaceAll('\\', '/').replace(/^\.?\//, '')
    for (const { folder } of this.resources) for (const ending of ['', ...endings]) if (this.known.has(folder + plain + ending) && (ending || /\.\w+$/.test(plain))) return folder + plain + ending
    return undefined
  }

  /** A picture as Flint takes it (see `picture` in build.mjs): its bytes, or undefined with a note. */
  picture(path, how, most) {
    return this.sized(path, how, most)?.png
  }

  sized(path, how, most) {
    if (!path) return undefined
    const file = this.fileOf(path, ['.png', '.tga'])
    if (!file) return void this.note(`there is no picture ${path}`)
    const key = `${file} ${how} ${most}`
    if (!this.pictures.has(key)) {
      const made = this.try(file, () => host.picture(file, how, most))
      this.pictures.set(key, made && { png: made[0], width: made[1], height: made[2] })
    }
    return this.pictures.get(key)
  }

  pictures = new Map()

  /** Lets go of all that was read. */
  forget(texts = true) {
    this.pictures = new Map()
    this.languages = new Map()
    if (texts) this.read = undefined
  }

  /** The texts of each language: `{ en_US: Map }`. */
  get texts() {
    if (this.read) return this.read
    this.read = new Map()
    for (const pack of [...this.behaviours, ...this.resources]) {
      for (const file of pack.below('texts', '.lang')) {
        const language = file.slice('texts/'.length, -'.lang'.length)
        if (!this.read.has(language)) this.read.set(language, new Map())
        const texts = this.read.get(language)
        for (const line of this.text(pack.folder + file).split(/\r?\n/)) {
          const at = line.indexOf('=')
          if (at > 0 && !line.startsWith('##')) texts.set(line.slice(0, at).trim(), line.slice(at + 1).replace(/\t+#.*$/, '').trim())
        }
      }
    }
    return this.read
  }

  /** The texts for who reads `de_de`. */
  textsIn(language) {
    const exact = [...this.texts].find(([name]) => name.toLowerCase() === language)
    return (exact ?? [...this.texts].find(([name]) => name.slice(0, 2).toLowerCase() === language.slice(0, 2)))?.[1]
  }

  /** What a key is in English, or in the first language there is. */
  say(key) {
    const first = this.texts.get('en_US') ?? this.texts.get('en_GB')
    return first?.get(key) ?? [...this.texts.values()].map(texts => texts.get(key)).find(text => text !== undefined)
  }

  /**
   * What players read for a thing: the first of these keys (or texts) that says something, and for the other
   * languages under `as`.
   */
  named(keys, as, otherwise) {
    const key = keys.find(key => this.say(key) !== undefined)
    if (key !== undefined) {
      for (const [language, texts] of this.texts) if (texts.has(key)) this.translated(language, as, texts.get(key))
      return this.say(key)
    }
    // (A text that is no key.)
    return keys.find(key => key && !/^[\w.:]+$/.test(key)) ?? otherwise
  }

  languages = new Map()
  translated(language, key, text) {
    const code = language.toLowerCase()
    if (!this.languages.has(code)) this.languages.set(code, {})
    this.languages.get(code)[key] = text
  }
}

/** `ruby_sword` as a name to read, for what has none: `Ruby Sword`. */
export const title = name => name.replace(/(^|_)(\w)/g, (_, gap, letter) => (gap ? ' ' : '') + letter.toUpperCase())

/** The version of a pack: `[1, 2, 0]` or a text. */
export const versionOf = version => (Array.isArray(version) ? version.join('.') : typeof version === 'string' ? version : '1.0.0')
