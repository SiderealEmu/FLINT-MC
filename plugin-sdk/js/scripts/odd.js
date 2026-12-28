// What looks wrong in a file of a plugin before it runs: for scripts as Flint reads them, and for plugins as they are built.
import { neverThere } from './nowhere.js'
import { nothingThere } from './reads.js'
import { neverTheSame } from './same.js'

/**
 * What looks wrong in a file, `[line, why]`. `tables`: `flint:tables`. The second: what `lowered` found in the file. `isThere(name)`:
 * whether a name is there that the file does not make, and `meant(name, line)`: what to say if it is not. `asks(code)`: what somebody
 * meant who wants something that only the server has. `block(line, name, id)`: hears of the blocks that something is compared with.
 */
export function oddIn(tables, { reads, same, nowhere }, { isThere, meant, asks = () => undefined, block = () => {} }) {
  const odd = []
  for (const [line, ...read] of reads) {
    const why = nothingThere(tables, asks, (...one) => void block(line, ...one), ...read)
    // (`item.data.door` reads `item.data` as well. And that events have no object is told once of each of them.)
    if (why && !odd.some(([at, one]) => one === why && (at === line || /^there is no event object/.test(why)))) odd.push([line, why])
  }
  // (`player.inventory.addItem('bread')` reads `player.inventory` as well.)
  const inside = odd.map(([line, why]) => `${line} ${/^there is no ([\w$.]+)\.[\w$]+: /.exec(why)?.[1]} is a function,`)
  // (`onInteract({ player, pos })`: what is read of the event that there is not.)
  const events = odd.filter(([, why]) => /^there is no event object/.test(why)).map(([line]) => line)
  const told = odd.filter(([line, why]) => !inside.some(one => `${line} ${why}`.startsWith(one)) && !(events.includes(line) && /^there is no \w+\.\w+: /.test(why)))
  return [...told, ...neverTheSame(tables, same), ...neverThere(tables, isThere, meant, nowhere)]
}
