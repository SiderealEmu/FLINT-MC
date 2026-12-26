// Where something is in the plugin's own files. `lib/build.mjs` makes the table: a line of the
// built file, and the file and line it is from (no file: the SDK's own), for each that jumps.
// (`script`: the same for a plugin that the server reads as it is, see scripts/script.js.)

/** The lines of a stack, by the plugin's own files, without those of the SDK. */
export function readable(stack, table, script = []) {
  const lines = []
  for (const line of String(stack).split('\n')) {
    let own = true
    const now = line.replace(/\(?(?:(?:[\w-]+:)?user\.js|(<input>)):(\d+)(?::\d+)?\)?/, (_, evaluated, number) => {
      const at = (evaluated ? script : table).findLast(([first]) => first <= Number(number))
      own = Boolean(at?.[1])
      return own ? `(${at[1]}:${at[2] + Number(number) - at[0]})` : ''
    })
    if (own && line.trim() && !line.endsWith('(native)')) lines.push(now)
  }
  return lines
}
