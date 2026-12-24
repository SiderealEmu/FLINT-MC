// Bedrock command check against Flint: the command list follows the player's permission
// level, typed commands run, and their output reaches the client (chat, game mode,
// scoreboard sidebar, title, boss bar, kick). A second player, whose game is in German, reads all
// of that in German (the server fetches the game's German words when it first needs them).
// The server must read console commands from a file: node bcommands.js <port> <console file>
// appends "op BedOp" to it partway through.
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

async function main() {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedOp', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    ;(c.got[n] = c.got[n] || []).push(p)
  })
  c.on('error', e => console.log('ERR', e && e.message))
  let start
  c.once('start_game', p => { start = p })
  await new Promise(r => c.once('spawn', r))
  await sleep(800)
  const names = () => { const l = c.got.available_commands || []; return l.length ? l[l.length - 1].command_data.map(d => d.name) : [] }
  const first = names()
  check('command list sent on join', first.length > 5, first.length + ' commands')
  check('a regular player sees /list and /trigger but not /gamemode', first.includes('list') && first.includes('trigger') && !first.includes('gamemode'), first.join(' '))
  const texts = () => (c.got.text || []).map(t => t.message)
  const run = async (cmd, ms) => {
    c.got.text = []
    c.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(ms || 400)
    return texts()
  }
  let r = await run('/gamemode creative')
  check('a regular player is refused /gamemode', r.some(t => t.includes('Unknown or incomplete command')), short(r))

  fs.appendFileSync(consoleFile, 'op BedOp\n')
  await sleep(800)
  const opNames = names()
  check('/op sends a longer command list', opNames.includes('gamemode') && opNames.includes('scoreboard') && opNames.length > first.length, opNames.length + ' commands')
  const tp = (c.got.available_commands || []).slice(-1)[0]
  const tpCmd = tp && tp.command_data.find(d => d.name === 'teleport')
  const aliasEnum = tpCmd && tp.enums[tpCmd.alias]
  const aliases = aliasEnum ? aliasEnum.values.map(i => tp.enum_values[i]) : []
  check('aliases are listed (tp for teleport)', aliases.includes('tp'), short(aliases))
  // What may follow a command: its parameters, and the names it takes.
  const command = n => tp.command_data.find(d => d.name === n) || { overloads: [] }
  const params = (n, i) => ((command(n).overloads[i] || {}).parameters || []).map(p => p.parameter_name)
  check('/give takes whom, an item and a count, or any text', short(params('give', 0)) === '["targets","item","count"]' && short(params('give', 1)) === '["args"]', short(command('give').overloads))
  const words = n => { const e = tp.enums.find(e => e.name === n); return e ? e.values.map(i => tp.enum_values[i]) : [] }
  check('items, blocks, mobs, effects and sounds are listed', words('item_name').includes('diamond_sword') && words('block_name').includes('oak_stairs') && words('mob_name').includes('creeper') && words('mob_effect_name').includes('speed') && words('sound_name').includes('block.anvil.land'), ['item_name', 'block_name', 'mob_name', 'mob_effect_name', 'sound_name'].map(n => words(n).length).join(' '))
  const live = n => (tp.dynamic_enums.find(e => e.name === n) || {}).values || []
  check('names of this world are listed', live('time_name').includes('day') && live('operator_name').includes('BedOp') && live('function_name').length > 0, tp.dynamic_enums.map(e => e.name + ' ' + e.values.length).join(', '))

  r = await run('/gamemode creative')
  const gm = (c.got.set_player_game_type || []).slice(-1)[0]
  check('/gamemode creative switches the game mode', r.some(t => t.includes('Set own game mode to Creative Mode')) && gm, short(r) + ' ' + short(gm))

  c.got.update_soft_enum = []
  await run('/team add fresh', 2600)
  const told = c.got.update_soft_enum
  check('a new team is told to the client', told.length === 1 && told[0].enum_type === 'team_name' && told[0].options.includes('fresh') && told[0].action_type === 'update', short(told))
  await run('/team remove fresh')

  // The keys held on foot, as a data pack's condition sees them.
  const press = (move, flags) => c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: start.player_position, move_vector: move, head_yaw: 0,
    input_data: ['vertical_collision', ...flags], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: 0n, delta: { x: 0, y: 0, z: 0 },
    analogue_move_vector: move, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: move,
  })
  const held = async keys => (await run(`/execute if predicate {type:entity_properties,entity:this,predicate:{'type_specific/player':{input:{${keys}}}}}`)).some(t => t.includes('Test passed'))
  press({ x: 0, z: 1 }, ['jump_down'])
  await sleep(200)
  const walking = await held('forward:1b,jump:1b,left:0b,backward:0b')
  press({ x: 0, z: 0 }, [])
  await sleep(200)
  check('a condition knows the keys held on foot', walking && await held('forward:0b,jump:0b'), short(texts()))

  r = await run('/say hi from bedrock')
  check('/say reaches Bedrock chat', r.some(t => t.includes('[BedOp] hi from bedrock')), short(r))

  await run('/scoreboard objectives add bk dummy "Bed Kills"')
  await run('/scoreboard objectives setdisplay sidebar bk')
  r = await run('/scoreboard players set BedOp bk 3')
  const disp = (c.got.set_display_objective || []).slice(-1)[0]
  const score = (c.got.set_score || []).flatMap(p => p.entries).filter(e => e.objective_name === 'bk').pop()
  check('the sidebar shows the objective', disp && disp.display_slot === 'sidebar' && disp.objective_name === 'bk' && disp.display_name.includes('Bed Kills'), short(disp))
  check('scores reach the sidebar', score && score.score === 3 && score.entry_type === 'player' && BigInt(score.entity_unique_id) === BigInt(start.entity_id), short(score))

  // The client takes the off hand only as a whole window (Geyser sends it so too).
  c.got.inventory_content = []
  await run('/item replace entity BedOp weapon.offhand with minecraft:shield')
  const off = (c.got.inventory_content || []).filter(p => p.window_id === 'offhand').pop()
  check('an item put in the off hand shows at once', off && off.input.length === 1 && off.input[0].network_id !== 0, short(off))
  await run('/item replace entity BedOp weapon.offhand with minecraft:air')
  const none = (c.got.inventory_content || []).filter(p => p.window_id === 'offhand').pop()
  check('and goes at once when it is taken', none && none.input.length === 1 && none.input[0].network_id === 0, short(none))

  await run('/title BedOp title "Hello"')
  const title = (c.got.set_title || []).find(t => t.type === 'set_title')
  check('/title shows a title', title && title.text.includes('Hello'), short(c.got.set_title))

  await run('/bossbar add flint:bbar "Bed Bar"')
  await run('/bossbar set flint:bbar players BedOp')
  const boss = (c.got.boss_event || []).find(b => b.type === 'show_bar')
  check('/bossbar shows a boss bar', boss && boss.title.includes('Bed Bar'), short(boss))
  // The game ignores a second show_bar while a bar is up.
  c.got.boss_event = []
  await run('/bossbar set flint:bbar name "Next Bar"')
  await run('/bossbar set flint:bbar value 50')
  const changed = c.got.boss_event || []
  check('its name changes', changed.some(b => b.type === 'set_bar_title' && b.title.includes('Next Bar')), short(changed))
  check('its value too', changed.some(b => b.type === 'set_bar_progress' && b.progress === 0.5), short(changed))
  check('and it is not shown a second time', !changed.some(b => b.type === 'show_bar'), short(changed))
  c.got.boss_event = []
  await run('/bossbar set flint:bbar color red')
  check('another color takes it down and up again', (c.got.boss_event || []).map(b => b.type).join() === 'hide_bar,show_bar', short(c.got.boss_event))

  await run('/particle minecraft:flame ~ ~1 ~ 0.3 0.3 0.3 0 5')
  const parts = c.got.spawn_particle_effect || []
  check('/particle shows Bedrock particles', parts.length === 5 && parts[0].particle_name === 'minecraft:basic_flame_particle', short(parts[0]) + ' x' + parts.length)

  r = await run('/data get storage flint:none')
  check('/data replies in Bedrock chat', r.some(t => t.includes('Storage flint:none has the following contents')), short(r))

  await german(run)

  fs.appendFileSync(consoleFile, 'kick BedOp Done testing\n')
  await sleep(800)
  const disc = (c.got.disconnect || [])[0]
  check('/kick disconnects with the reason', disc && JSON.stringify(disc).includes('Done testing'), short(disc))

  report()
  c.close()
  process.exit(0)
}

// What the server says to a player whose game is in German, while BedOp's stays in English.
async function german(run) {
  const d = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'BedDe', raknetBackend: 'jsp-raknet', version: '1.26.70', skinData: { LanguageCode: 'de_DE' } })
  d.got = {}
  d.on('error', e => console.log('ERR', e && e.message))
  d.on('packet', des => { const n = des.data.name; (d.got[n] = d.got[n] || []).push(des.data.params) })
  await new Promise(ok => d.once('spawn', ok))
  const heard = () => (d.got.text || []).map(t => t.message)
  const own = async cmd => {
    d.got.text = []
    d.queue('command_request', { command: cmd, origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
    await sleep(400)
    return heard()
  }
  // (The words take a moment to come, the first time.)
  let r = []
  for (let i = 0; i < 30; i++) { r = await own('/list'); if (r.some(t => /online: /.test(t) && /Spieler/.test(t))) break }
  check('the answer to a command is in German', r.some(t => /Spieler/.test(t) && /BedDe/.test(t)), short(r))
  r = await own('/nothing')
  check('so is a mistake in one', r.length > 0 && !r.some(t => t.includes('Unknown')), short(r))
  d.got.text = []
  let o = await run('/gamemode creative BedDe')
  check('what a command does to the player is told in German', heard().some(t => t.includes('Kreativmodus')) && o.some(t => t.includes('Creative Mode')), short([heard(), o]))
  await run('/title BedDe title {translate:"block.minecraft.crafting_table"}')
  check('and titles are', (d.got.set_title || []).some(t => t.text.includes('Werkbank')), short(d.got.set_title))
  await run('/bossbar add flint:de {translate:"block.minecraft.crafting_table"}')
  await run('/bossbar set flint:de players @a')
  check('and boss bars', (d.got.boss_event || []).some(b => (b.title || '').includes('Werkbank')), short(d.got.boss_event))
  await run('/bossbar remove flint:de')
  await run('/scoreboard objectives add de dummy {translate:"block.minecraft.crafting_table"}')
  await run('/scoreboard objectives setdisplay sidebar de')
  check('and the names of scoreboards', (d.got.set_display_objective || []).some(b => b.display_name.includes('Werkbank')), short(d.got.set_display_objective))
  await run('/scoreboard objectives remove de')
  d.got.inventory_slot = []
  await run('/item replace entity BedDe hotbar.0 with minecraft:filled_map[item_name={translate:"block.minecraft.crafting_table"}]')
  check('and the names of things', JSON.stringify([d.got.inventory_slot, d.got.inventory_content], (k, x) => typeof x === 'bigint' ? x.toString() : x).includes('Werkbank'), short(d.got.inventory_slot))
  await run('/summon minecraft:zombie ~ ~ ~ {NoAI:1b,CustomName:{translate:"block.minecraft.crafting_table"}}', 800)
  check('and of mobs', JSON.stringify(d.got.add_entity || [], (k, x) => typeof x === 'bigint' ? x.toString() : x).includes('Werkbank'), short((d.got.add_entity || []).slice(-1)))
  await run('/kill @e[type=zombie]')
  d.got.text = []
  o = await run('/kill BedDe', 800)
  const died = (d.got.death_info || []).slice(-1)[0]
  check('how they died is told in German, on the screen and in the chat', died && /get\u00f6tet/.test(JSON.stringify(died)) && heard().some(t => /get\u00f6tet/.test(t)) && o.some(t => t.includes('was killed')), short([died, heard(), o]))
  await run('/kick BedDe', 800)
  const gone = (d.got.disconnect || [])[0]
  check('and why they were kicked', gone && !JSON.stringify(gone).includes('Kicked by'), short(gone))
  d.close()
  await sleep(300)
}

function report() {
  let pass = 0
  for (const [n, ok, d] of results) { console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' -- ' + d)); if (ok) pass++ }
  console.log(`${pass}/${results.length} passed`)
}
main()
setTimeout(() => { report(); console.log('TIMEOUT'); process.exit(1) }, 90000)
