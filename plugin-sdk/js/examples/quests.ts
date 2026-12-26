// A script in TypeScript: put this file and the folder beside it into the server's plugins folder, and that is all.
// Every day has three quests, the same for everybody. What was done is told, and `/quests` has the rewards.
import type { Player } from 'flint-plugin'
import { quests, type Deed, type Quest } from './quests/list.ts'

/** What a player has done of the quests of a day, in their order. */
interface Diary {
  day: number
  quests: { times: number; rewarded: boolean }[]
}

const DAY = 86_400_000
const today = () => Math.floor(Date.now() / DAY)

/** The quests of a day. (Dice fall the same way every time they are thrown for it, also after a restart.) */
function questsOf(day: number): Quest[] {
  const dice = new Dice(day, 0, 0)
  const left = [...quests]
  return Array.from({ length: Math.min(settings.each_day, left.length) }, () => left.splice(dice.below(left.length), 1)[0])
}

function diaryOf(player: Player): Diary {
  const kept = storage.get<Diary>(player.uuid)
  const day = today()
  return kept?.day === day ? kept : { day, quests: questsOf(day).map(() => ({ times: 0, rewarded: false })) }
}

/** A player did something, with one of these. */
function did(player: Player | undefined, deed: Deed, what: string) {
  if (!player) return
  const diary = diaryOf(player)
  questsOf(diary.day).forEach((quest, i) => {
    const mine = diary.quests[i]
    if (quest.deed !== deed || (quest.what && quest.what !== what) || !mine || mine.times >= quest.times) return
    mine.times++
    storage.set(player.uuid, diary)
    if (mine.times < quest.times) server.sendActionBar(player, `§7${quest.title}: ${mine.times} of ${quest.times}`)
    else server.showToast(player, { title: quest.title, message: 'Done! /quests has your reward', icon: quest.reward[0] })
  })
}

const said = ([item, count]: Quest['reward']) => `${count} ${item.replace(/^\w+:/, '').replaceAll('_', ' ')}`

export default plugin({
  description: 'Three quests a day',
  settings: {
    each_day: { whole: 3, least: 1, most: 8, about: 'How many quests a day has.' },
  },
  commands: {
    quests: {
      description: "Shows today's quests and gives the rewards",
      async run({ player, reply }) {
        if (!player) return reply('This is for players')
        const { day, quests: mine } = diaryOf(player)
        const all = questsOf(day)
        const buttons = all.map(({ title, times, reward }, i) => {
          const { times: done = 0, rewarded = false } = mine[i] ?? {}
          const state = rewarded ? '§8Rewarded' : done >= times ? `§2Take ${said(reward)}` : `${done} of ${times}, for ${said(reward)}`
          return `${title}\n${state}`
        })
        const pictures = all.map(quest => ({ item: quest.reward[0] }))
        const hours = Math.ceil(((day + 1) * DAY - Date.now()) / 3_600_000)
        const body = `New ones come in ${hours} hour${hours === 1 ? '' : 's'}.`
        const chosen = await ask(player, { buttons: { title: 'Quests of the day', body, buttons, pictures } })
        if (chosen === undefined) return
        // (Time has passed: perhaps it is another day, and they may have two of these open.)
        const now = diaryOf(player)
        const [quest, its] = [all[chosen], now.quests[chosen]]
        if (now.day !== day || !its || its.rewarded) return
        if (its.times < quest.times) return reply(`§e${quest.title}: ${quest.how}`)
        its.rewarded = true
        storage.set(player.uuid, now)
        const [id, count] = quest.reward
        server.giveItem(player, { id, count })
        reply(`§aYou got ${said(quest.reward)}`)
      },
    },
  },
  onBlockBreak: (player, _, block) => did(player, 'harvest', block),
  onEntityDeath: (entity, killer) => did(killer === undefined ? undefined : server.getPlayer(killer), 'slay', entity.kind),
  onFish: (player, _, item) => did(player, 'fish', item.id),
  onBreed: (player, parent) => did(player, 'breed', parent.kind),
  onTrade: player => did(player, 'trade', ''),
})
