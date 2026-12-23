// Files a plugin can `import`: pictures and sounds as bytes, texts as text.
declare module '*.png' {
  const bytes: Uint8Array
  export default bytes
}
declare module '*.ogg' {
  const bytes: Uint8Array
  export default bytes
}
declare module '*.nbt' {
  const bytes: Uint8Array
  export default bytes
}
declare module '*.bin' {
  const bytes: Uint8Array
  export default bytes
}
declare module '*.txt' {
  const text: string
  export default text
}
declare module '*.html' {
  const text: string
  export default text
}
declare module '*.css' {
  const text: string
  export default text
}
declare module '*.svg' {
  const text: string
  export default text
}
declare module '*.sql' {
  const text: string
  export default text
}
declare module '*.mcfunction' {
  const text: string
  export default text
}
