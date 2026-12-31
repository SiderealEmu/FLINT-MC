// `cooldown: '1d'` of a command: how long each player waits until they can use it again. It is kept in the plugin's
// storage, so a restart changes nothing about it.
import { server } from './server.js'

const units = [['d', 86_400], ['h', 3_600], ['min', 60], ['s', 1]]
/** `1 d 3 h`, `5 min 3 s`, `42 s`. */
function inWords(ms) {
  const left = Math.ceil(ms / 1000)
  const first = units.findIndex(([, of]) => left >= of)
  return units.slice(first, first + 2).flatMap(([unit, of], i) => {
    const many = Math.floor((i ? left % units[first][1] : left) / of)
    return many ? [`${many} ${unit}`] : []
  }).join(' ')
}

/** Lets a player use a command now, or says how long they have to wait. `back`: it was not used after all. */
export function turnOf(player, command, ticks) {
  const [key, now, whole] = [`cooldown:${command}:${player.uuid}`, Date.now(), ticks * 50]
  // (It may have been made shorter since.)
  const left = Math.min(Number(server.storageGet(key) ?? 0) - now, whole)
  if (left > 0) return { wait: `You can use /${command} again in ${inWords(left)}` }
  server.storageSet(key, String(now + whole))
  return { back: () => server.storageDelete(key) }
}
