// The package as an ES module: the same functions as `require('html-to-markdown-converter')`.
import binding from './index.js'

export const { Conversion, ConversionError, InputTooLargeError, InvalidOptionError, convert, convertAsync, convertUrl } = binding
export default binding
