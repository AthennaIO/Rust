import { useId } from 'react'

const SKIN = '/public/images/minerva-skin.webp'
const IRIS = '/public/images/minerva-iris.webp'

/** The colors and the filters that every owl of the page uses. */
export function OwlColors() {
  return (
    <svg width="0" height="0" style={{ position: 'absolute' }} aria-hidden="true">
      <defs>
        <radialGradient id="pupil" cx=".42" cy=".36" r=".7">
          <stop offset="0" stopColor="var(--owl-ink-2)" />
          <stop offset=".55" stopColor="var(--owl-ink)" />
          <stop offset="1" stopColor="var(--owl-ink)" />
        </radialGradient>
        <radialGradient id="lidded" cx=".48" cy=".34" r=".5">
          <stop offset="0" stopColor="var(--owl-lit)" stopOpacity=".2" />
          <stop offset=".55" stopColor="var(--owl-lit)" stopOpacity=".07" />
          <stop offset="1" stopColor="var(--owl-lit)" stopOpacity="0" />
        </radialGradient>
        <filter id="soft" x="-30%" y="-30%" width="160%" height="160%">
          <feGaussianBlur stdDeviation="1.1" />
        </filter>
        <filter id="softer" filterUnits="userSpaceOnUse" x="100" y="120" width="500" height="280">
          <feGaussianBlur stdDeviation="7" />
        </filter>
      </defs>
    </svg>
  )
}

/** One eye. The script moves the parts with a class. */
function Eye({ id, x }: { id: string; x: number }) {
  const round = `M${x - 84} 258a84 84 0 0 1 168 0a84 84 0 0 1 -168 0Z`

  return (
    <>
      <clipPath id={id}>
        <path className="hole" data-x={x} d={round} />
      </clipPath>
      <circle className="lidded" cx={x} cy="258" r="87" fill="url(#lidded)" opacity="0" />
      <g clipPath={`url(#${id})`}>
        <image href={IRIS} x="130" y="160" width="440" height="196" />
        <g className="pupil">
          <circle cx={x + 1} cy="256" r="51" fill="url(#pupil)" filter="url(#soft)" />
        </g>
        <g className="shine" fill="var(--owl-light)" filter="url(#soft)">
          <circle cx={x + 17} cy="235" r="15.5" />
          <circle cx={x - 17} cy="277" r="6" opacity=".28" />
        </g>
        <path
          className="shadow"
          data-x={x}
          fill="none"
          stroke="var(--owl-shade)"
          strokeWidth="20"
          strokeOpacity=".5"
          filter="url(#softer)"
        />
      </g>
      <path className="crease" data-x={x} fill="var(--owl-shade)" opacity="0" />
    </>
  )
}

/** Minerva. `resources/browser/owl.js` gives her life. */
export function Owl() {
  const id = `owl${useId().replace(/\W/g, '')}`

  return (
    <svg className="owl" viewBox="0 0 700 700" aria-hidden="true">
      <image href={SKIN} width="700" height="700" />
      <Eye id={`${id}l`} x={232} />
      <Eye id={`${id}r`} x={467} />
    </svg>
  )
}
