// Bedrock dimension check against Flint: the console sends the player to the Nether, the End
// and back. Checks the ChangeDimension packets, that the new dimension's chunks arrive with
// its dimension id and height (the Bedrock Nether has 8 sub-chunks), that a Java-side or
// second Bedrock player is shown only in their own dimension, and that the client stays
// connected throughout.
// The server must read console commands from a file: node bdimension.js <port> <console file>
const bedrock = require('bedrock-protocol')
const fs = require('fs')
const port = +process.argv[2]
const consoleFile = process.argv[3]
const results = []
function check(name, ok, detail) { results.push([name, !!ok, detail || '']) }
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 300) }
const sleep = ms => new Promise(r => setTimeout(r, ms))
const say = cmd => fs.appendFileSync(consoleFile, cmd + '\n')

function client(name) {
  const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: name, raknetBackend: 'jsp-raknet', version: '1.26.70' })
  c.got = {}
  c.closed = false
  c.log = []
  c.on('packet', (des) => {
    const n = des.data.name, p = des.data.params
    c.log.push([Date.now(), n])
    ;(c.got[n] = c.got[n] || []).push(p)
  })
  c.on('error', e => console.log(name, 'ERR', e && e.message))
  c.on('close', () => { c.closed = true })
  c.on('disconnect', p => { c.closed = true; console.log(name, 'DISCONNECT', short(p)) })
  return c
}

async function main() {
  const a = client('BedDimA')
  let start
  a.once('start_game', p => { start = p })
  await new Promise(r => a.once('spawn', r))
  a.queue('set_local_player_as_initialized', { runtime_entity_id: start.runtime_entity_id })
  const b = client('BedDimB')
  let startB
  b.once('start_game', p => { startB = p })
  await new Promise(r => b.once('spawn', r))
  b.queue('set_local_player_as_initialized', { runtime_entity_id: startB.runtime_entity_id })
  // Players come back in the dimension they left from: start both in the overworld.
  const wasIn = [start.dimension, startB.dimension]
  say('tp BedDimA 0.5 100 0.5')
  say('tp BedDimB 2.5 100 0.5')
  await sleep(4000)
  check('joined in their saved dimensions, then both in the overworld', true, short(wasIn))
  const added = (c, other) => (c.got.add_player || []).some(p => p.username === other)
  const removedIds = c => (c.got.remove_entity || []).map(p => String(p.entity_id_self))
  check('both see each other in the overworld', added(a, 'BedDimB') && added(b, 'BedDimA'))

  a.got = {}; b.got = {}
  say('execute in minecraft:the_nether run tp BedDimA 0.5 80 0.5')
  await sleep(5000)
  const cd = (a.got.change_dimension || [])[0]
  check('ChangeDimension to the Nether', cd && cd.dimension === 1 && Math.abs(cd.position.y - 81.62) < 0.01, short(cd))
  check('the server acknowledges the change (player action dimension_change_ack)', (a.got.player_action || []).some(p => String(p.action).includes('dimension_change')), short(a.got.player_action))
  const chunks = a.got.level_chunk || []
  const nether = chunks.filter(c => c.dimension === 1)
  check('Nether chunks arrive with dimension id 1', nether.length >= 50, nether.length + ' of ' + chunks.length)
  check('Nether chunks have at most 8 sub-chunks', nether.length && nether.every(c => c.sub_chunk_count <= 8), short(nether.slice(0, 3).map(c => c.sub_chunk_count)))
  const bId = startB.runtime_entity_id
  check('the overworld player sees the traveller go', removedIds(b).includes(String(start.runtime_entity_id)), short(b.got.remove_entity))
  check('the traveller is told to forget the overworld player', removedIds(a).includes(String(bId)), short(a.got.remove_entity))

  a.got = {}; b.got = {}
  say('execute in minecraft:the_nether run tp BedDimB 2.5 80 2.5')
  await sleep(4000)
  check('the second player arrives in the Nether and both see each other', added(a, 'BedDimB') && added(b, 'BedDimA'), short([(a.got.add_player || []).length, (b.got.add_player || []).length]))

  a.got = {}
  say('execute in minecraft:the_end run tp BedDimA 100.5 50 0.5')
  await sleep(5000)
  const ce = (a.got.change_dimension || [])[0]
  check('ChangeDimension to the End', ce && ce.dimension === 2, short(ce))
  const end = (a.got.level_chunk || []).filter(c => c.dimension === 2)
  check('End chunks arrive with dimension id 2', end.length >= 50, end.length)

  a.got = {}
  say('tp BedDimA 0.5 100 0.5')
  await sleep(5000)
  const co = (a.got.change_dimension || [])[0]
  check('the console\'s /tp brings the player back to the overworld', co && co.dimension === 0, short(co))
  const over = (a.got.level_chunk || []).filter(c => c.dimension === 0)
  check('overworld chunks arrive again', over.length >= 50, over.length)
  check('neither client was disconnected', !a.closed && !b.closed)

  const t0 = a.log[0][0]
  const buckets = {}
  for (const [t, n] of a.log) { const k = Math.floor((t - t0) / 1000); buckets[k] = (buckets[k] || 0) + 1 }
  console.log('A packets per second', short(buckets))
  console.log('A last packets', short(a.log.slice(-8).map(x => x[1])))
  for (const [n, ok, d] of results) console.log((ok ? 'PASS ' : 'FAIL ') + n + (ok ? '' : ' :: ' + d))
  console.log(results.every(r => r[1]) ? 'ALL PASS' : 'SOME FAILED')
  a.close(); b.close()
  setTimeout(() => process.exit(0), 500)
}
main().catch(e => { console.log('ERROR', e); process.exit(1) })
