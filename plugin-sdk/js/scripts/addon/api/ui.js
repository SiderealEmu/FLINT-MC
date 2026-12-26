// `@minecraft/server-ui`: forms that players fill in.
import { server } from '../../../sdk/server.js'
import { waitFor } from '../../../sdk/waiting.js'
import { own, short, textOf } from './core.js'
import { itemOf } from './ids.js'
import { ofForms } from './values.js'

const closed = { canceled: true, cancelationReason: 'UserClosed' }
/** Shows it and waits. `undefined`: they closed it, or left. */
const shown = (player, form) => waitFor('form', server.showForm(player.flint, form), player.flint)

/** The picture on a button: one of the add-on's own, or the item that the game's picture shows. */
function pictureOf(path) {
  if (!path) return undefined
  const icon = own.icons.get(path.replace(/\.png$/, ''))
  if (icon) return { icon }
  const name = /([^/]+?)(\.png)?$/.exec(path)[1]
  const item = itemOf(name)
  return item && server.items().some(one => one.id === item) ? { item } : undefined
}

export class ActionFormData {
  constructor() {
    this.said = { title: '', body: [], buttons: [] }
  }
  title(text) {
    this.said.title = text
    return this
  }
  body(text) {
    this.said.body.push(text)
    return this
  }
  label(text) {
    return this.body(text)
  }
  header(text) {
    return this.body({ rawtext: [{ text: '§l' }, typeof text === 'object' ? text : { text }, { text: '§r' }] })
  }
  divider() {
    return this
  }
  button(text, picture) {
    this.said.buttons.push({ text, picture })
    return this
  }
  async show(player) {
    const { title, body, buttons } = this.said
    const say = text => textOf(text, player)
    // (One that only says something needs a button to be closed with.)
    const all = buttons.length ? buttons : [{ text: 'OK' }]
    const selection = await shown(player, { buttons: { title: say(title), body: body.map(say).join('\n\n'), buttons: all.map(one => say(one.text)), pictures: all.map(one => pictureOf(one.picture)) } })
    return selection === undefined || !buttons.length ? { ...closed } : { canceled: false, selection }
  }
}

export class MessageFormData {
  constructor() {
    this.said = { title: '', body: '', button1: '', button2: '' }
  }
  async show(player) {
    const { title, body, button1, button2 } = Object.fromEntries(Object.entries(this.said).map(([key, text]) => [key, textOf(text, player)]))
    const yes = await shown(player, { confirm: { title, body, yes: button1, no: button2 } })
    return yes === undefined ? { ...closed } : { canceled: false, selection: yes ? 0 : 1 }
  }
}
for (const part of ['title', 'body', 'button1', 'button2']) {
  MessageFormData.prototype[part] = function (text) {
    this.said[part] = text
    return this
  }
}

/** What stands behind the names of a field: an object since version 2, before that one after another. */
const more = (given, ...names) => (given.length === 1 && given[0] !== null && typeof given[0] === 'object' && !given[0].rawtext ? given[0] : Object.fromEntries(names.map((name, i) => [name, given[i]])))

export class ModalFormData {
  constructor() {
    this.said = { title: '', fields: [], submit: '' }
  }
  title(text) {
    this.said.title = text
    return this
  }
  submitButton(text) {
    this.said.submit = text
    return this
  }
  add(make) {
    this.said.fields.push(make)
    return this
  }
  label(text) {
    return this.add(say => ({ label: say(text) }))
  }
  header(text) {
    return this.add(say => ({ label: `§l${say(text)}` }))
  }
  divider() {
    return this.add(() => ({ label: '' }))
  }
  toggle(label, ...given) {
    const { defaultValue = false } = more(given, 'defaultValue')
    return this.add(say => ({ toggle: { label: say(label), initial: Boolean(defaultValue) } }))
  }
  textField(label, placeholder = '', ...given) {
    const { defaultValue = '' } = more(given, 'defaultValue')
    return this.add(say => ({ text: { label: say(label), placeholder: say(placeholder), initial: say(defaultValue), maxLength: 256 } }))
  }
  dropdown(label, options, ...given) {
    const { defaultValueIndex = 0 } = more(given, 'defaultValueIndex')
    return this.add(say => ({ dropdown: { label: say(label), options: options.map(say), initial: defaultValueIndex } }))
  }
  slider(label, min, max, ...given) {
    const { valueStep = 1, defaultValue = min } = more(given, 'valueStep', 'defaultValue')
    return this.add(say => ({ slider: { label: say(label), min, max, step: valueStep || 1, initial: defaultValue } }))
  }
  async show(player) {
    const say = text => textOf(text, player)
    const { title, fields, submit } = this.said
    const formValues = await shown(player, { input: { title: say(title), fields: fields.map(make => make(say)), submit: say(submit) } })
    return formValues === undefined ? { ...closed } : { canceled: false, formValues }
  }
}

export const uiManager = { closeAllForms: player => server.closeForm(player.flint) }
export const serverUi = { ActionFormData, MessageFormData, ModalFormData, uiManager, ...ofForms, FormRejectError: class FormRejectError extends Error {} }
export { short }
