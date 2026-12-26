// The particle effects of an add-on (`particles/*.json`, as Snowstorm writes them). Bedrock's game plays such a file itself,
// and Flint plays it for Java's.

/** What a plugin adds for each, by the add-on's id. */
export function particlesOf(addon, names) {
  const all = new Map()
  for (const [, file] of addon.all(addon.resources, 'particles')) {
    const { identifier: id, basic_render_parameters: { texture } = {} } = file.particle_effect?.description ?? {}
    if (typeof id !== 'string') continue
    if (/^minecraft:/.test(id)) {
      addon.note(`${id} stays as it is: an add-on's changes to the game's own particles are not taken`)
      continue
    }
    // (Without a picture there is a note about it already.)
    const picture = addon.picture(texture ?? 'textures/particle/particles', 'whole', 512)
    if (picture) all.set(id.toLowerCase(), { name: names.nameOf(id), texture: picture, file: JSON.stringify(file) })
  }
  return all
}
