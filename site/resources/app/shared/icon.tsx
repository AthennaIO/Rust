import type { ReactNode } from 'react'

const SHAPES: Record<string, ReactNode> = {
  arrow: <path d="M5 12h14M13 6l6 6-6 6" />,
  chevron: <path d="m6 9 6 6 6-6" />,
  search: (
    <>
      <circle cx="11" cy="11" r="7" />
      <path d="m20 20-4-4" />
    </>
  ),
  copy: (
    <>
      <path d="M15 5V4a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h1" />
      <rect x="9" y="8" width="12" height="13" rx="2" />
    </>
  ),
  // The two sheets become a tick when the text is copied.
  prompt: (
    <>
      <path className="back" d="M15 5V4a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h1" />
      <rect className="front" x="9" y="8" width="12" height="13" rx="2" />
      <path className="tick" d="m4 12.5 5.2 5.2L20 7" />
    </>
  ),
  open: <path d="M14 3h7v7M21 3l-9 9M18 14v5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h5" />,
  note: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="M12 11v5.5M12 7.5v.01" />
    </>
  ),
  tip: (
    <path d="M9 18h6M10 21.5h4M8.5 14.5a6 6 0 1 1 7 0c-.6.5-.9 1-.9 1.8H9.4c0-.8-.3-1.3-.9-1.8Z" />
  ),
  warning: <path d="M12 3.5 2.8 19.5h18.4ZM12 10v4.5M12 17v.01" />,
  caution: (
    <>
      <circle cx="12" cy="12" r="9" />
      <path d="m6 6 12 12" />
    </>
  )
}

export function Icon({ name }: { name: string }) {
  return (
    <svg viewBox="0 0 24 24" aria-hidden="true">
      {SHAPES[name]}
    </svg>
  )
}
