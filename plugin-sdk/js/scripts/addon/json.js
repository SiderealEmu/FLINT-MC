// JSON as Bedrock reads it.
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
