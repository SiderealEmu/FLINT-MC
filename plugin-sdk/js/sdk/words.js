// Words in braces that stand for something: `Hello {player}, you have {bank.balance}!`.
import { server } from './server.js'

/** What says something for the plugin's own words (run.js puts it there): a text, or undefined. */
export const own = { names: new Set(), say: () => undefined }

const asText = said => (said === undefined || said === null ? undefined : String(said))
export const sayWord = (word, detail, about) => asText(own.say(word, detail, about))

/** Puts the plugin's own words in and has `others` fill in what is between those. */
export function fill(text, names, mine, others) {
  const rest = part => (part.includes('{') ? others(part) : part)
  let [out, done] = ['', 0]
  // (The last brace before the end is where a word may begin.)
  for (const found of text.matchAll(/\{([^{}|:]*)(?::([^{}|]*))?(?:\|([^{}]*))?\}/g)) {
    const [whole, name, detail = '', otherwise = ''] = found
    if (!names.has(name)) continue
    out += rest(text.slice(done, found.index)) + (mine(name, detail) ?? otherwise)
    done = found.index + whole.length
  }
  return out + rest(text.slice(done))
}

/** Fills in the words of a text: the game's, other plugins' and this one's own. */
export function fillIn(text, about) {
  const player = typeof about === 'number' ? server.getPlayer(about) : (about ?? undefined)
  return fill(String(text), own.names, (name, detail) => sayWord(name, detail, player), part => server.fillIn(part, player))
}
