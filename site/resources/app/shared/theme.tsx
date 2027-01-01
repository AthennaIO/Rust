import { Moon, Sun } from 'lucide-react'
import { Glyph } from './glyph'

/** Changes between the light and the dark theme, in `browser/theme.js`. */
export function ThemeButton() {
  return (
    <button type="button" className="turn-theme" aria-label="Change the theme">
      <span className="sky">
        <Glyph of={Moon} />
        <Glyph of={Sun} />
      </span>
      <span className="name">Dark</span>
    </button>
  )
}
