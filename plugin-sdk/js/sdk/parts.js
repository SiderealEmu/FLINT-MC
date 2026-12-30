// Words as the game's `/tellraw` has them, `{ text: '[yes]', color: 'green', click_event: { ... } }`: here they are texts
// with `§` codes, and pieces for `server.sendParts` where a click on them does something.
import { isPlain } from './shapes.js'

const colours = ['black', 'dark_blue', 'dark_green', 'dark_aqua', 'dark_red', 'dark_purple', 'gold', 'gray', 'dark_gray', 'blue', 'green', 'aqua', 'red', 'light_purple', 'yellow', 'white']
const looks = { bold: 'l', italic: 'o', underlined: 'n', strikethrough: 'm', obfuscated: 'k' }
const [ofClick, ofHover] = [['click', 'clickEvent', 'click_event'], ['hover', 'hoverEvent', 'hover_event']]
const fields = new Set(['text', 'extra', 'color', 'colour', ...Object.keys(looks), ...ofClick, ...ofHover, 'font', 'insertion', 'type'])

/** Whether this is one of them: a text with nothing beside it that they do not have. */
export const isWords = value => isPlain(value) && typeof value.text === 'string' && Object.keys(value).every(name => fields.has(name))
/** One of them, or a list of texts and at least one of them. */
export const areWords = value => isWords(value) || (Array.isArray(value) && value.some(isWords) && value.every(one => typeof one === 'string' || isWords(one)))

/** The code of a colour: by its name, or `#eb7010`, which is a code as well. */
function codeOf(colour) {
  const at = colours.indexOf(String(colour).replace(/[- ]/g, '_').replace(/(?<=[a-z])(?=[A-Z])/g, '_').toLowerCase())
  if (at >= 0) return at.toString(16)
  if (!isAnyColour(colour)) throw new TypeError(`color is ${JSON.stringify(colour)}, and texts have ${colours.join(', ')} or '#ff8800'`)
  return colour.toLowerCase()
}
const isAnyColour = is => /^#[0-9a-f]{6}$/i.test(is)

/** A text whose letters go from one colour to the next: `gradient('Welcome', '#ff0000', '#ffff00')`. */
export function gradient(text, ...through) {
  const letters = [...String(text)]
  const wrong = through.find(one => !isAnyColour(one))
  if (wrong !== undefined || !through.length) throw new TypeError(`gradient goes from one colour to others, such as '#ff8800', and ${wrong === undefined ? 'has none' : `one is ${JSON.stringify(wrong)}`}`)
  const stops = through.map(one => [1, 3, 5].map(at => parseInt(one.slice(at, at + 2), 16)))
  const step = (stops.length - 1) / Math.max(1, letters.length - 1)
  return letters.map((letter, i) => {
    if (letter === ' ') return letter
    const at = Math.min(Math.floor(i * step), stops.length - 1)
    const [from, to] = [stops[at], stops[at + 1] ?? stops[at]]
    return `§#${from.map((one, k) => Math.round(one + (to[k] - one) * (i * step - at)).toString(16).padStart(2, '0')).join('')}${letter}`
  }).join('')
}

const does = { run_command: 'runCommand', suggest_command: 'suggestCommand', open_url: 'openUrl', copy_to_clipboard: 'copy' }
/** What a click does, as `sendParts` wants it. */
function clickOf(value) {
  if (typeof value === 'string') return value.startsWith('/') ? { runCommand: value } : /^https?:/.test(value) ? { openUrl: value } : value
  if (!isPlain(value) || typeof value.action !== 'string') return value
  const [action, what] = [does[value.action], value.value ?? value.command ?? value.url]
  if (!action || what === undefined) throw new TypeError(`a click has the action ${JSON.stringify(value.action)}, and here one can ${Object.keys(does).join(', ')}, with its \`value\``)
  return { [action]: String(what) }
}
/** What is said while the mouse is on it. */
function hoverOf(value) {
  if (isPlain(value) && typeof value.action === 'string') {
    if (value.action !== 'show_text') throw new TypeError(`hover has the action ${JSON.stringify(value.action)}, and here it can show_text, with its \`value\``)
    value = value.value ?? value.contents ?? value.text
  }
  return inCodes(value)
}

/** The pieces they are made of, each with its codes: what is in `extra` is like what it is in, unless it says otherwise. */
export function piecesOf(value, above = {}) {
  if (typeof value === 'string') return value ? [{ codes: above.codes ?? '', text: value, click: above.click, hover: above.hover }] : []
  if (Array.isArray(value)) {
    // (All that follows the first of a list is in it.)
    const [first, ...rest] = value
    return isWords(first) ? piecesOf({ ...first, extra: [...(first.extra ?? []), ...rest] }, above) : value.flatMap(one => piecesOf(one, above))
  }
  if (!isWords(value)) throw new TypeError(`${JSON.stringify(value)} is no text: a text, or { text, color, extra, ... }`)
  const [click, hover] = [ofClick, ofHover].map(names => names.map(name => value[name]).find(own => own !== undefined && own !== null))
  const style = { ...above, ...Object.fromEntries(Object.keys(looks).filter(name => typeof value[name] === 'boolean').map(name => [name, value[name]])) }
  const colour = value.color ?? value.colour
  if (colour !== undefined && colour !== null) style.colour = codeOf(colour)
  if (click) style.click = clickOf(click)
  if (hover) style.hover = hoverOf(hover)
  style.codes = [style.colour, ...Object.keys(looks).map(name => style[name] && looks[name])].filter(Boolean).map(code => `§${code}`).join('')
  return [value.text, ...(value.extra ?? [])].flatMap(one => piecesOf(one, style))
}

/** Them as a text with codes; whatever else it is as it is. */
export function inCodes(value) {
  if (!areWords(value)) return value
  let [out, last] = ['', '']
  for (const { codes, text } of piecesOf(value)) {
    out += codes === last ? text : (last && '§r') + codes + text
    // (A text can have codes of its own.)
    last = text.includes('§') ? '§' : codes
  }
  return out
}

/** What `sendParts` is given for a message, if a click on it does something or there is more to say of it. */
export function clickable(message) {
  if (!areWords(message)) return undefined
  const all = piecesOf(message)
  return all.some(one => one.click !== undefined || one.hover !== undefined) ? all.map(inPart) : undefined
}
const inPart = ({ codes, text, click, hover }) => ({ text: codes + text, ...(click !== undefined && { click }), ...(hover !== undefined && { hover }) })
/** The same for the pieces that `sendParts` has been given: each is by itself. */
export const asParts = pieces => (Array.isArray(pieces) ? pieces.flatMap(one => (isWords(one) ? piecesOf(one).map(inPart) : [one])) : isWords(pieces) ? piecesOf(pieces).map(inPart) : pieces)
