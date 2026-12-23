// The Bedrock half of tools/cross_save_bot.py, which starts it: joins, runs the commands that
// come on its input ("cmd /link"), and writes what the client is told, a JSON object a line.
// usage: node bcrosssave.js <port> <name>
const bedrock = require('bedrock-protocol')
const [port, name] = [+process.argv[2], process.argv[3]]
const say = o => console.log(JSON.stringify(o, (k, v) => typeof v === 'bigint' ? v.toString() : v))

const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const leave = () => { try { c.disconnect() } catch (e) {} setTimeout(() => process.exit(0), 200) }
let me
c.on('error', e => say({ error: String(e && e.message) }))
c.on('close', () => { say({ closed: true }); process.exit(0) })
c.on('packet', des => {
  const { name: n, params: p } = des.data
  if (n === 'start_game') { me = String(p.runtime_entity_id); say({ start: me, own: c.profile && c.profile.uuid }) }
  if (n === 'text') say({ text: p.message })
  if (n === 'disconnect') { say({ kicked: p.message }); setTimeout(leave, 100) }
  if (n === 'player_list') for (const r of [].concat((p.records && p.records.records) || p.records || [])) if (r.username) say({ listed: r.username, uuid: r.uuid, id: String(r.entity_unique_id) })
  if (n === 'inventory_content') say({ inventory: p.window_id, items: (p.input || []).filter(i => i && i.network_id).length })
  if (n === 'available_commands') say({ commands: p.command_data.map(d => d.name).filter(x => /^(link|unlink|crosssave)$/.test(x)) })
  if (n === 'update_attributes' && String(p.runtime_entity_id) === me) for (const a of p.attributes) if (a.name === 'minecraft:player.level') say({ level: a.current })
})
c.once('spawn', () => say({ spawned: true }))
let rest = ''
process.stdin.on('data', d => {
  const lines = (rest + d).split('\n')
  rest = lines.pop()
  for (const l of lines) {
    if (l === 'leave') return leave()
    if (l.startsWith('cmd ')) c.queue('command_request', { command: l.slice(4), origin: { type: 'player', uuid: '00000000-0000-0000-0000-000000000000', request_id: '', player_entity_id: 0n }, internal: false, version: '1' })
  }
})
process.stdin.on('end', leave)
