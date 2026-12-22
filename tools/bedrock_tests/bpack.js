// A Bedrock player joins a world whose data pack adds biomes, enchantments and the like
// (tools/parity/world_packs.py's "entries" world): the biome list names the new biome, the
// chunks use its id, and the player spawns and stays on.
// usage: node bpack.js <port> <biome id> <console file or ->
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const [port, biome, consoleFile] = [+process.argv[2], process.argv[3], process.argv[4] || '-']
const sleep = ms => new Promise(r => setTimeout(r, ms))
let bad = 0
function check(name, ok, detail) { console.log(ok ? 'ok  ' : 'FAIL', name, detail || ''); if (!ok) bad++ }

// The biome ids of a level_chunk's 3D biome sections, whatever follows the sub chunks.
function varint(b, i) { let v = 0, s = 0; for (;;) { const c = b[i++]; v |= (c & 127) << s; s += 7; if (!(c & 128)) return [v, i] } }

async function main() {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'PackBed', raknetBackend: 'jsp-raknet', version: '1.26.70' })
  const got = {}
  c.on('packet', des => { const n = des.data.name; (got[n] = got[n] || []).push(des.data.params) })
  c.on('error', e => { console.log('ERR', e && e.message); bad++ })
  let closed = false
  c.on('close', () => { closed = true })
  await new Promise((resolve, reject) => { c.once('spawn', resolve); setTimeout(() => reject(new Error('no spawn after 20 s')), 20000) })
  await sleep(1500)
  const defs = got.biome_definition_list && got.biome_definition_list[0]
  const names = defs ? (defs.string_list || []) : []
  check('the biome list came', defs, defs && Object.keys(defs).join(','))
  check('it names ' + biome, names.includes(biome), names.filter(n => n.includes(':')).slice(0, 5).join(' '))
  const own = defs && (defs.biome_definitions || []).find(d => names[d.name_index] === biome)
  check('the new biome has an id', own && own.biome_id >= 30000, JSON.stringify(own).slice(0, 400))
  const chunks = got.level_chunk || []
  check('chunks came', chunks.length > 0, chunks.length)
  // Its id in a biome palette is a zigzag varint.
  let zz = own ? own.biome_id * 2 : 0; const enc = []
  while (zz > 127) { enc.push((zz & 127) | 128); zz >>>= 7 } enc.push(zz)
  const has = chunks.filter(k => k.payload.includes(Buffer.from(enc))).length
  check('the chunks use it', has > 0, has + ' of ' + chunks.length)
  if (consoleFile !== '-') {
    fs.appendFileSync(consoleFile, 'give PackBed minecraft:diamond_sword[enchantments={"fl:zap":2,"minecraft:sharpness":7}]\n')
    await sleep(800)
    const slots = (got.inventory_slot || []).slice(-1)[0]
    check('an item with the new enchantment arrives', slots, JSON.stringify(slots, (k, v) => typeof v === 'bigint' ? v.toString() : v).slice(0, 500))
  }
  await sleep(500)
  check('still connected', !closed)
  c.close()
  process.exit(bad ? 1 : 0)
}
main().catch(e => { console.log('FAIL', e.message); process.exit(1) })
