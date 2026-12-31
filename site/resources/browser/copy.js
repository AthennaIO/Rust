import { $, $$ } from './dom.js'
import { label } from './motion.js'

// Safari only copies after a request when it receives the promise of the text.
const write = text =>
  typeof text === 'string'
    ? navigator.clipboard.writeText(text)
    : navigator.clipboard.write([new ClipboardItem({ 'text/plain': text })])

const markdown = async url => {
  const response = await fetch(url)

  if (!response.ok) throw new Error(`${url} answered ${response.status}`)

  return new Blob([await response.text()], { type: 'text/plain' })
}

$$('.copy').forEach(button => {
  const was = button.textContent
  const page = button.dataset.markdown
  let timer = 0

  button.onclick = async () => {
    let ok = true

    try {
      await write(page ? markdown(page) : $('pre', button.closest('figure')).innerText)
    } catch {
      ok = false
    }

    label(button, ok ? 'Copied' : 'Copy failed', ok)
    clearTimeout(timer)
    timer = setTimeout(() => label(button, was), 1800)
  }
})
