// Before the first paint, so the page neither flashes in the other theme nor moves for who
// asked for less motion.
if (!matchMedia('(prefers-reduced-motion: reduce)').matches) {
  document.documentElement.classList.add('moves')
}

try {
  if (localStorage.theme === 'dark' && location.pathname.startsWith('/docs')) {
    document.documentElement.dataset.theme = 'dark'
  }
} catch {
  // A browser without storage has the light theme.
}
