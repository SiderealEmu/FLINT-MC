// Scripts in TypeScript (`plugins/welcome.ts`) lose their types before anything else is done with them. What is left
// stays on its line. Nobody checks the types here: that is for editors.
import { transform } from 'sucrase'

/** The JavaScript in this TypeScript. */
export function typeless(source) {
  try {
    return transform(source, { transforms: ['typescript'], disableESTransforms: true }).code
  } catch (error) {
    // (Its columns begin at one, those of the parser for JavaScript at zero.)
    if (error.loc) error.loc = { line: error.loc.line, column: error.loc.column - 1 }
    throw error
  }
}
