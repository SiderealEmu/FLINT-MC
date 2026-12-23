// A plugin that cannot be built.
const luck = () => {
  throw new Error('no luck')
}
luck()
export default {}
