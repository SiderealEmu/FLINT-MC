// A script: shops on signs. An operator writes on a sign
//
//     [Shop]
//     16 bread
//     2 emerald
//
// and whoever uses it buys 16 loaves of bread for two emeralds. Put this file into the server's plugins folder, and that
// is all.
const head = '§1[Shop]'

/** What a line of a sign names, `16 bread` or `Iron Sword`: undefined if there is no such item. */
const goods = line => {
  const [, count = 1, name] = /^(?:(\d+) +)?(\D.*)$/.exec(line.trim()) ?? []
  const word = name?.toLowerCase()
  const found = server.items().find(item => [item.id, item.id.replace('minecraft:', ''), item.name.toLowerCase()].includes(word))
  return found && Number(count) > 0 ? { id: found.id, count: Number(count), called: `${count} ${found.name}` } : undefined
}

export default plugin({
  description: 'Shops on signs: [Shop], 16 bread, 2 emerald',
  onSignChange(player, pos, front, [title, sells, costs, more]) {
    // (On Bedrock a player can write colours, too.)
    if (title.replace(/§./g, '').trim().toLowerCase() !== '[shop]') return
    if (player.opLevel < 2) {
      player.sendMessage('§cOnly operators open shops.')
      return false
    }
    if (!goods(sells) || !goods(costs)) {
      player.sendMessage('§cUnder [Shop] stands what it sells and what that costs, like "16 bread" and "2 emerald".')
      return false
    }
    player.sendMessage(`§aThis shop sells ${goods(sells).called} for ${goods(costs).called}.`)
    return [head, sells, costs, more]
  },
  onInteract(player, hand, item, block) {
    const [title, sells, costs] = (block && server.signLines(block)) ?? []
    if (title !== head) return
    const [ware, price] = [goods(sells), goods(costs)]
    if (!ware || !price) player.sendMessage('§cThis shop is closed.')
    else if (player.countItems(price.id) < price.count) player.sendMessage(`§cThat costs ${price.called}.`)
    else if (player.roomFor(ware.id) < ware.count) player.sendMessage('§cYou have no room for that.')
    else {
      player.takeItem(price.id, price.count)
      for (let left = ware.count; left > 0; left -= 64) player.giveItem({ id: ware.id, count: Math.min(left, 64) })
      player.playSound('entity.experience_orb.pickup')
      player.sendMessage(`§aYou bought ${ware.called}.`)
    }
    // (Or the game lets them write on it.)
    return false
  },
})
