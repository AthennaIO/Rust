import { $, still } from './dom.js'

// The button of the theme. `public/start.js` reads the choice before the first paint.
const themeB = $('.turn-theme'),
  html = document.documentElement,
  name = () => ($('.name', themeB).textContent = html.dataset.theme ? 'Light' : 'Dark')
name()
const turnTheme = () => {
  html.dataset.theme ? delete html.dataset.theme : (html.dataset.theme = 'dark')
  try {
    localStorage.theme = html.dataset.theme ? 'dark' : 'light'
  } catch {}
  name()
}
themeB.onclick = () => {
  if (still || !document.startViewTransition) return turnTheme()
  const r = themeB.getBoundingClientRect(),
    x = r.left + r.width / 2,
    y = r.top + r.height / 2,
    far = Math.hypot(Math.max(x, innerWidth - x), Math.max(y, innerHeight - y))
  document.startViewTransition(turnTheme).ready.then(() =>
    html.animate(
      { clipPath: [`circle(0 at ${x}px ${y}px)`, `circle(${far}px at ${x}px ${y}px)`] },
      {
        duration: 620,
        easing: 'cubic-bezier(.3,0,.1,1)',
        pseudoElement: '::view-transition-new(root)'
      }
    )
  )
}
