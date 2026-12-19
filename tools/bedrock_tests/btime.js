// Day/night and weather check for a Bedrock client, on a world made with
// `tools/time_bot.py prep` (overworld clock at 13000, raining for 60 more ticks).
// usage: node btime.js <port>
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Sundial', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}, log = []
c.on('packet', (des) => { const n = des.data.name; (got[n] = got[n] || []).push(des.data.params) })
c.on('error', e => log.push('ERR ' + (e && e.message)))
let sg = null, tick = 0n
c.on('start_game', p => { sg = p })
c.on('spawn', () => {
  c.queue('set_local_player_as_initialized', { runtime_entity_id: 1n })
  setInterval(() => {
    if (!sg) return
    c.queue('player_auth_input', {
      pitch: 0, yaw: 0, position: sg.player_position, move_vector: { x: 0, z: 0 }, head_yaw: 0,
      input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
      interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
      analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
    })
  }, 50)
})
// li64 decodes as [high, low].
const tickOf = t => Array.isArray(t) ? t[0] * 4294967296 + (t[1] >>> 0) : Number(t)
setTimeout(() => {
  const rule = sg && sg.gamerules.find(r => r.name === 'dodaylightcycle')
  const lev = (got.level_event || []).map(p => [p.event, p.data])
  const rain = lev.filter(e => e[0] === 'start_rain' || e[0] === 'stop_rain')
  const checks = [
    ['StartGame time near 13000', sg && tickOf(sg.current_tick) >= 13000 && tickOf(sg.current_tick) < 13100, sg && sg.current_tick],
    ['StartGame rain level 1', sg && sg.rain_level === 1, sg && sg.rain_level],
    ['dodaylightcycle on', rule && rule.value === true, rule],
    ['rain fades out with level events', rain.length > 20 && rain[rain.length - 1][0] === 'stop_rain' && rain[rain.length - 2][1] < 1000, rain.slice(-3)],
    ['no decode errors', log.length === 0, log],
  ]
  let ok = true
  for (const [n, pass, v] of checks) { console.log((pass ? 'PASS ' : 'FAIL ') + n + ' ' + JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}, 14000)
