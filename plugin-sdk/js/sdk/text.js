// Text and bytes. (The engine plugins run on has nothing for it.)

/** The bytes of a text, in UTF-8. */
export function utf8(text) {
  const out = []
  for (const char of String(text)) {
    let code = char.codePointAt(0)
    if (code >= 0xd800 && code <= 0xdfff) code = 0xfffd
    if (code < 0x80) out.push(code)
    else if (code < 0x800) out.push(0xc0 | (code >> 6), 0x80 | (code & 63))
    else if (code < 0x10000) out.push(0xe0 | (code >> 12), 0x80 | ((code >> 6) & 63), 0x80 | (code & 63))
    else out.push(0xf0 | (code >> 18), 0x80 | ((code >> 12) & 63), 0x80 | ((code >> 6) & 63), 0x80 | (code & 63))
  }
  return Uint8Array.from(out)
}

/** The text that UTF-8 bytes are; what is no text becomes `�`. */
export function text(bytes) {
  const out = []
  for (let i = 0; i < bytes.length; ) {
    const first = bytes[i++]
    if (first < 0x80) {
      out.push(first)
      continue
    }
    const more = first >= 0xf0 && first < 0xf5 ? 3 : first >= 0xe0 && first < 0xf0 ? 2 : first >= 0xc2 && first < 0xe0 ? 1 : 0
    let code = more ? first & (0x3f >> more) : 0xfffd
    let read = 0
    while (read < more && (bytes[i] & 0xc0) === 0x80) {
      code = (code << 6) | (bytes[i++] & 63)
      read++
    }
    const least = [0, 0x80, 0x800, 0x10000][more]
    const isText = more && read === more && code >= least && code <= 0x10ffff && !(code >= 0xd800 && code <= 0xdfff)
    out.push(isText ? code : 0xfffd)
  }
  let all = ''
  for (let i = 0; i < out.length; i += 4096) all += String.fromCodePoint(...out.slice(i, i + 4096))
  return all
}
