// JSON as Bedrock reads it.

/** Whether two things of JSON are the same, in whatever order they name what they have. */
export function alike(a, b) {
  if (a === b) return true
  if (typeof a !== 'object' || typeof b !== 'object' || !a || !b || Array.isArray(a) !== Array.isArray(b)) return false
  const keys = Object.keys(a)
  return keys.length === Object.keys(b).length && keys.every(key => key in b && alike(a[key], b[key]))
}

const string = '"(?:[^"\\\\]|\\\\[^])*"'
const comments = new RegExp(`${string}|//[^\\n]*|/\\*[^]*?\\*/`, 'g')
const commas = new RegExp(`${string}|,(?=\\s*[}\\]])`, 'g')
const breaks = /[\n\r\t]/g

/** With comments, and commas before a closing bracket. */
export function looseJson(text) {
  text = text.replace(/^\uFEFF/, '')
  try {
    return JSON.parse(text)
  } catch {
    const plain = text.replace(comments, part => (part[0] === '"' ? part : ' ')).replace(commas, part => (part[0] === '"' ? part.replace(breaks, ' ') : ''))
    return JSON.parse(plain)
  }
}
