// Bedrock creative picks: take a full stack of creative item #1 into hotbar 0, an enchanted
// book into hotbar 1, then delete the first stack (creative destroy).
const bedrock = require('bedrock-protocol')
const port = +process.argv[2]
function short(v) { return String(JSON.stringify(v, (k, x) => typeof x === 'bigint' ? x.toString() : x)).slice(0, 500) }
const c = bedrock.createClient({ host: '127.0.0.1', port, offline: true, username: 'Builder', raknetBackend: 'jsp-raknet', version: '1.26.70' })
const got = {}
c.on('packet', d => { (got[d.data.name] = got[d.data.name] || []).push(d.data.params) })
c.on('error', e => console.log('ERR', e && e.message))
const sleep = ms => new Promise(r => setTimeout(r, ms))
function slot(type, s, id) { return { slot_type: { container_id: type, dynamic_container_id: undefined }, slot: s, stack_id: id || 0 } }
c.once('spawn', async () => {
  await sleep(1000)
  const items = got.creative_content[0].items
  const book = items.find(i => i.item.network_id === items.find(x => x.item.extra && x.item.extra.has_nbt && x.item.extra.nbt && JSON.stringify(x.item.extra.nbt).includes('ench')).item.network_id)
  console.log('creative item 1:', short(items[0].item), '\nbook entry', book.entry_id, short(book.item.extra))
  c.queue('item_stack_request', { requests: [
    { request_id: -1, actions: [{ type_id: 'craft_creative', legacy_type_id: 12, item_id: items[0].entry_id, times_crafted: 1 },
      { type_id: 'take', legacy_type_id: 0, count: 64, source: slot('creative_output', 50, 0), destination: slot('hotbar', 0, 0) }], custom_names: [], cause: 'chat_public' },
    { request_id: -3, actions: [{ type_id: 'craft_creative', legacy_type_id: 12, item_id: book.entry_id, times_crafted: 1 },
      { type_id: 'take', legacy_type_id: 0, count: 1, source: slot('creative_output', 50, 0), destination: slot('hotbar', 1, 0) }], custom_names: [], cause: 'chat_public' }] })
  await sleep(500)
  const resp = (got.item_stack_response || []).flatMap(p => p.responses)
  console.log('responses', short(resp))
  const id0 = resp[0] && resp[0].containers ? resp[0].containers[0].slots[0].item_stack_id : 0
  c.queue('item_stack_request', { requests: [{ request_id: -5, actions: [{ type_id: 'destroy', legacy_type_id: 4, count: 64, source: slot('hotbar', 0, id0) }], custom_names: [], cause: 'chat_public' }] })
  await sleep(500)
  const r2 = (got.item_stack_response || []).flatMap(p => p.responses).find(r => r.request_id === -5)
  console.log('destroy', short(r2))
  const ok = resp.length === 2 && resp.every(r => r.status === 'ok') && resp[0].containers[0].slots[0].count === 64 && resp[1].containers[0].slots[0].count === 1 && r2 && r2.status === 'ok' && r2.containers[0].slots[0].count === 0
  console.log(ok ? 'CREATIVE PASS' : 'CREATIVE FAIL')
  c.disconnect(); setTimeout(() => process.exit(0), 200)
})
setTimeout(() => { console.log('TIMEOUT'); process.exit(1) }, 30000)
