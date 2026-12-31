import { $, still } from './dom.js'

// Motion: a label that rolls to its new text, and a button that grows with it
export const SPRING =
  'linear(0,.007 1.5%,.17 9%,.51 18%,.8 28%,.96 38%,1.03 48%,1.045 56%,1.03 66%,1.008 80%,1)'
const OUT = 'cubic-bezier(.16,1,.3,1)'
export const move = (e, k, o) =>
  still ? null : e.animate(k, { easing: OUT, fill: 'backwards', ...o })
export const label = (b, text, done) => {
  let l = $('.lbl', b)
  if (!l) {
    l = document.createElement('span')
    l.className = 'lbl'
    l.textContent = b.textContent
    b.replaceChildren(l)
  }
  const w = b.offsetWidth
  b.classList.toggle('done', !!done)
  if (still) {
    l.textContent = text
    return
  }
  l.getAnimations().forEach(a => a.cancel())
  l.animate(
    [
      { opacity: 1, transform: 'none' },
      { opacity: 0, transform: 'translateY(-9px)' }
    ],
    { duration: 110, easing: 'ease-in' }
  ).onfinish = () => {
    l.textContent = text
    const to = b.offsetWidth
    if (to !== w)
      b.animate([{ width: w + 'px' }, { width: to + 'px' }], { duration: 460, easing: SPRING })
    l.animate(
      [
        { opacity: 0, transform: 'translateY(11px)' },
        { opacity: 1, transform: 'none' }
      ],
      { duration: 420, easing: SPRING }
    )
  }
}
