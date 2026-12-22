// Bedrock armor stands against a creative-mode Flint with RCON on: a stand is Bedrock's own
// armor stand, turned by its one Java angle; a small one is drawn at half size, a marker has
// no box; a hidden stand with a shown name and nothing on is floating text (no size, not
// invisible, lifted by its height), and turns invisible once it wears something; a tap with
// a helmet in hand puts it on (heard as armor going on), a tap by height takes a part off;
// a hit makes it shake and is heard, two hits in a row break it into items; the item stands
// one up on the tapped block.
// usage: node bstand.js <bedrock port> <rcon port> [rcon password]
const bedrock = require('bedrock-protocol')
const net = require('net')
const port = +process.argv[2], rconPort = +process.argv[3], rconPass = process.argv[4] || 'parity'
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail === undefined ? '' : detail]) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 500) }
const sleep = ms => new Promise(r => setTimeout(r, ms))

function rconClient() {
  const s = net.connect(rconPort, '127.0.0.1')
  let buf = Buffer.alloc(0), id = 0
  const waiting = new Map()
  s.on('data', d => {
    buf = Buffer.concat([buf, d])
    while (buf.length >= 4 && buf.length >= buf.readInt32LE(0) + 4) {
      const n = buf.readInt32LE(0), rid = buf.readInt32LE(4), body = buf.slice(12, n + 2).toString()
      buf = buf.slice(n + 4)
      const w = waiting.get(rid)
      if (w) { waiting.delete(rid); w(body) }
    }
  })
  const send = (kind, text) => new Promise(resolve => {
    const b = Buffer.from(text + '\0\0'), h = Buffer.alloc(12)
    h.writeInt32LE(b.length + 8, 0); h.writeInt32LE(++id, 4); h.writeInt32LE(kind, 8)
    waiting.set(id, resolve); s.write(Buffer.concat([h, b]))
  })
  return { login: () => send(3, rconPass), cmd: t => send(2, t), close: () => s.end() }
}
const after = (t, mark) => String(t).split(mark)[1]

const name = 'BedStand'
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params) })
c.on('error', e => { console.log('ERR', e && e.message); results.push(['no decode errors', false, e && e.message]) })

const st = { pos: null }
let tick = 0n
function input() {
  c.queue('player_auth_input', {
    pitch: 0, yaw: 0, position: st.pos, move_vector: { x: 0, z: 0 }, head_yaw: 0,
    input_data: ['vertical_collision'], input_mode: 'mouse', play_mode: 'normal', interaction_model: 'crosshair',
    interact_rotation: { x: 0, z: 0 }, tick: tick++, delta: { x: 0, y: 0, z: 0 },
    transaction: undefined, item_stack_request: undefined, block_action: undefined,
    analogue_move_vector: { x: 0, z: 0 }, camera_orientation: { x: 0, y: 0, z: 1 }, raw_move_vector: { x: 0, z: 0 },
  })
}

function finish() {
  let ok = true
  for (const [n, pass, v] of results) { console.log((pass ? 'PASS ' : 'FAIL ') + n + (v === '' ? '' : ' ' + v)); ok = ok && pass }
  console.log(ok ? 'ALL PASS' : 'SOME FAILED')
  process.exit(ok ? 0 : 1)
}

c.once('spawn', async () => {
  const sg = got.start_game[0]
  c.queue('set_local_player_as_initialized', { runtime_entity_id: sg.runtime_entity_id })
  st.pos = { ...sg.player_position }
  setInterval(input, 50)
  const rcon = rconClient()
  await rcon.login()
  await sleep(1200)
  const fx = Math.floor(sg.player_position.x), fy = Math.round(sg.player_position.y - 1.62), fz = Math.floor(sg.player_position.z)
  await rcon.cmd(`op ${name}`)
  await rcon.cmd(`gamemode creative ${name}`)
  await rcon.cmd('gamerule spawn_mobs false')
  await rcon.cmd('kill @e[type=!player]')
  await rcon.cmd(`fill ${fx - 4} ${fy} ${fz - 4} ${fx + 6} ${fy + 4} ${fz + 6} air`)
  await rcon.cmd(`fill ${fx - 4} ${fy - 1} ${fz - 4} ${fx + 6} ${fy - 1} ${fz + 6} stone`)
  await rcon.cmd(`tp ${name} ${fx + 0.5} ${fy} ${fz + 0.5}`)
  await rcon.cmd(`clear ${name}`)
  await sleep(600)
  st.pos = { x: fx + 0.5, y: fy + 1.62, z: fz + 0.5 }

  const meta = (p, key) => { const m = (p.metadata || []).find(m => m.key === key); return m && m.value }
  const count = n => (got[n] || []).length
  const since = (n, from) => (got[n] || []).slice(from)
  const datas = id => (got.set_entity_data || []).filter(p => BigInt(p.runtime_entity_id) === id)
  const lastData = (id, key) => { const m = datas(id).flatMap(p => p.metadata).filter(m => m.key === key); return m.length ? m[m.length - 1].value : undefined }
  const moves = id => (got.move_entity || []).filter(p => BigInt(p.runtime_entity_id) === id)
  const sounds = from => since('level_sound_event', from).map(p => [p.sound_id, p.entity_type])
  const heard = (from, sound) => sounds(from).some(s => s[0] === sound)
  const data = async (sel, path) => after(await rcon.cmd(`data get entity ${sel} ${path}`), 'entity data: ')
  const near = (a, b) => Math.abs(a - b) < 1e-3
  // Summon a stand; returns its add_entity packet.
  const summon = async (x, z, nbt, y) => {
    const n = count('add_entity')
    await rcon.cmd(`summon armor_stand ${x} ${y === undefined ? fy : y} ${z} ${nbt}`)
    await sleep(500)
    return since('add_entity', n).find(p => p.entity_type === 'minecraft:armor_stand')
  }
  const id = p => p && BigInt(p.runtime_id)
  // A tap or a hit on an entity; Bedrock sends where on it in world coordinates.
  const use = (eid, action, at) => c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use_on_entity', actions: [],
    transaction_data: { entity_runtime_id: eid, action_type: action, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: undefined }, player_pos: st.pos, click_pos: at || { x: 0, y: 0, z: 0 } } } })
  const clean = async () => { await rcon.cmd('kill @e[type=armor_stand]'); await rcon.cmd('kill @e[type=item]'); await rcon.cmd(`clear ${name}`); await sleep(300) }

  // ---- How stands look. ----
  const [sx, sz] = [fx + 2.5, fz + 0.5]
  let p = await summon(sx, sz, '{Rotation:[90f,0f]}')
  check('a stand is Bedrock\'s armor stand, at its place', p && near(p.position.x, sx) && near(p.position.y, fy) && near(p.position.z, sz), short(p && p.position))
  check('turned by its one angle', p && near(p.yaw, 90) && near(p.head_yaw, 90) && near(p.pitch, 0), short(p && [p.pitch, p.yaw, p.head_yaw]))
  check('full size', p && near(meta(p, 'scale'), 1) && near(meta(p, 'boundingbox_width'), 0.5) && near(meta(p, 'boundingbox_height'), 1.975), short(p && [meta(p, 'scale'), meta(p, 'boundingbox_width'), meta(p, 'boundingbox_height')]))
  await clean()
  // A pose Java knows by its angles: Bedrock's nearest of thirteen, the head turned as in Java.
  p = await summon(sx, sz, '{Tags:["p"],Pose:{LeftArm:[-90f,0f,0f],RightArm:[-90f,0f,0f],Head:[0f,30f,0f]}}')
  const poses = (got.animate_entity || []).filter(q => q.runtime_entity_ids.some(r => BigInt(r) === id(p)))
  check('a pose comes as the nearest one Bedrock has', p && meta(p, 'armor_stand_pose_index') > 0, short(p && meta(p, 'armor_stand_pose_index')))
  check('with the head turned by an animation', poses.length === 1 && /v\.head_rotation_y=-?30;/.test(poses[0].stop_condition), short(poses))
  const np = datas(id(p)).length
  await rcon.cmd('data merge entity @e[tag=p,limit=1] {Pose:{LeftArm:[0f,0f,0f],RightArm:[0f,0f,0f],Head:[0f,0f,0f]}}')
  await sleep(400)
  check('and goes back with it', datas(id(p)).slice(np).some(q => q.metadata.some(m => m.key === 'armor_stand_pose_index')), short(datas(id(p)).slice(np)))
  await clean()
  p = await summon(sx, sz, '{Small:1b}')
  check('a small stand is drawn at half size', p && near(meta(p, 'scale'), 0.5) && near(meta(p, 'boundingbox_width'), 0.25) && near(meta(p, 'boundingbox_height'), 0.9875), short(p && [meta(p, 'scale'), meta(p, 'boundingbox_width'), meta(p, 'boundingbox_height')]))
  await clean()
  p = await summon(sx, sz, '{Marker:1b}')
  check('a marker has no box', p && meta(p, 'boundingbox_width') === 0 && meta(p, 'boundingbox_height') === 0, short(p && [meta(p, 'boundingbox_width'), meta(p, 'boundingbox_height')]))
  await clean()
  p = await summon(sx, sz, '{CustomName:"Quiet"}')
  check('a name that is not set to show is not shown', p && meta(p, 'nametag') === '', short(p && meta(p, 'nametag')))
  await clean()

  // ---- Floating text: hidden, named, bare. ----
  p = await summon(sx, sz, '{Invisible:1b,CustomName:"Hello",CustomNameVisible:1b,Tags:["h"]}')
  const h = id(p)
  let flags = p && meta(p, 'flags')
  check('a hidden stand with a shown name is floating text: no size, not invisible', p && meta(p, 'scale') === 0 && flags && !flags.invisible && meta(p, 'nametag') === 'Hello' && meta(p, 'always_show_nametag') === 1,
    short(p && [meta(p, 'scale'), flags && flags.invisible, meta(p, 'nametag'), meta(p, 'always_show_nametag')]))
  check('lifted by its height, so the name is where Java draws it', p && near(p.position.y, fy + 1.975), short(p && p.position))
  const nm = moves(h).length
  await rcon.cmd('item replace entity @e[tag=h,limit=1] armor.head with iron_helmet')
  await sleep(600)
  flags = lastData(h, 'flags')
  const back = moves(h).slice(nm).pop()
  check('once it wears something it is invisible at full size, showing the armor', flags && flags.invisible && near(lastData(h, 'scale'), 1), short([flags && flags.invisible, lastData(h, 'scale')]))
  check('and back at its own height', back && near(back.position.y, fy), short(back && back.position))
  const worn = since('mob_armor_equipment', 0).filter(q => BigInt(q.runtime_entity_id) === h).pop()
  check('its helmet is shown', worn && worn.helmet && worn.helmet.network_id !== 0, short(worn))
  await clean()
  p = await summon(sx, sz, '{Invisible:1b}')
  flags = p && meta(p, 'flags')
  check('a hidden stand without a name is simply invisible', flags && flags.invisible && near(meta(p, 'scale'), 1), short(p && [flags && flags.invisible, meta(p, 'scale')]))
  await clean()

  // ---- Dressing by tapping. ----
  p = await summon(sx, sz, '{Tags:["d"]}')
  let s = id(p)
  await rcon.cmd(`item replace entity ${name} weapon.mainhand with iron_helmet`)
  await sleep(300)
  let n = count('level_sound_event')
  use(s, 'interact', { x: sx, y: fy + 1.7, z: sz })
  await sleep(600)
  check('a tap with a helmet in hand puts it on', /iron_helmet/.test(await data('@e[tag=d,limit=1]', 'equipment.head.id')), short(await data('@e[tag=d,limit=1]', 'equipment')))
  check('heard as armor going on', heard(n, 'armor.equip_iron'), short(sounds(n)))
  const shown = since('mob_armor_equipment', 0).filter(q => BigInt(q.runtime_entity_id) === s).pop()
  check('and shown on the stand', shown && shown.helmet && shown.helmet.network_id !== 0, short(shown))
  await clean()
  p = await summon(sx, sz, '{Tags:["a"],equipment:{head:{id:"iron_helmet"},chest:{id:"iron_chestplate"},legs:{id:"iron_leggings"},feet:{id:"iron_boots"}}}')
  s = id(p)
  await rcon.cmd(`gamemode survival ${name}`)
  await sleep(300)
  const took = []
  for (const height of [0.3, 0.7, 1.2, 1.7]) {
    await rcon.cmd(`clear ${name}`)
    await sleep(200)
    use(s, 'interact', { x: sx, y: fy + height, z: sz })
    await sleep(500)
    took.push((await data(name, 'SelectedItem.id') || '').replace(/"|minecraft:/g, ''))
  }
  check('an empty hand takes what the tapped height wears', short(took) === short(['iron_boots', 'iron_leggings', 'iron_chestplate', 'iron_helmet']), short(took))
  await clean()

  // ---- Hits. ----
  p = await summon(fx + 3.5, sz, '{Tags:["x"],equipment:{head:{id:"iron_helmet"}}}')
  s = id(p)
  n = count('level_sound_event')
  let ne = count('level_event')
  use(s, 'attack')
  await sleep(600)
  // (As BDS 1.26.71: how much it still shakes, counted down, and world events for its sounds.)
  const events = from => since('level_event', from).map(q => q.event)
  const shook = datas(s).flatMap(q => q.metadata).filter(m => m.key === 'hurt_time' || m.key === 11).map(m => Number(m.value))
  check('a hit makes it shake', shook[0] === 9 && shook.slice(-1)[0] === 0, short(shook))
  check('and is heard', events(ne).includes('sound_armor_stand_hit'), short(events(ne)))
  check('it still stands', (await data('@e[tag=x,limit=1]', 'Pos')) !== undefined)
  await sleep(600)
  ne = count('level_event')
  const ni = count('add_item_entity')
  use(s, 'attack')
  use(s, 'attack')
  await sleep(700)
  check('two hits in a row break it', (await data('@e[tag=x,limit=1]', 'Pos')) === undefined && (got.remove_entity || []).some(q => BigInt(q.entity_id_self) === s), short(since('remove_entity', 0).slice(-3)))
  check('heard breaking', events(ne).includes('sound_armor_stand_break'), short(events(ne)))
  check('into its item and what it wore', since('add_item_entity', ni).length === 2, short(since('add_item_entity', ni).map(q => q.item && q.item.network_id)))
  await rcon.cmd(`gamemode creative ${name}`)
  await clean()

  // ---- The item stands one up. ----
  await rcon.cmd(`item replace entity ${name} weapon.mainhand with armor_stand`)
  await sleep(300)
  ne = count('level_event')
  const na = count('add_entity')
  c.queue('inventory_transaction', { transaction: { legacy: { legacy_request_id: 0, legacy_transactions: undefined }, transaction_type: 'item_use', actions: [],
    transaction_data: { action_type: 'click_block', trigger_type: 'player_input', block_position: { x: fx + 2, y: fy - 1, z: fz + 2 }, face: 1, hotbar_slot: 0, hand: 'main_hand',
      held_item: { network_id: 0, count: 0, metadata: 0, has_stack_id: false, block_runtime_id: 0, extra: { has_nbt: 'false', can_place_on: [], can_destroy: [] } }, player_pos: st.pos, click_pos: { x: 0.5, y: 1, z: 0.5 }, block_runtime_id: 0, client_prediction: 'success', client_cooldown_state: 'off' } } })
  await sleep(700)
  p = since('add_entity', na).find(q => q.entity_type === 'minecraft:armor_stand')
  check('the item stands one up on the tapped block', p && near(p.position.x, fx + 2.5) && near(p.position.y, fy) && near(p.position.z, fz + 2.5), short(p && p.position))
  check('heard being placed', events(ne).includes('sound_armor_stand_place'), short(events(ne)))
  await clean()
  rcon.close()
  finish()
})
setTimeout(() => { check('finished in time', false); finish() }, 60000)
