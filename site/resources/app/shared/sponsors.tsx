import { SPONSOR } from './links'

const DIAMOND = [
  { name: 'OneTik', url: 'https://onetik.io', image: 'onetik.webp' },
  { name: 'Zap API', url: 'https://zapapi.io', image: 'zapapi.webp', font: 'inter' }
]

export function Sponsors() {
  return (
    <div className="spon">
      <p className="tier">Diamond</p>
      <div>
        {DIAMOND.map(({ name, url, image, font }) => (
          <a key={name} href={url} rel="sponsored">
            <img src={`/public/images/${image}`} alt="" width="38" height="38" />
            <span className={font}>{name}</span>
          </a>
        ))}
      </div>
      <a className="join" href={SPONSOR}>
        Become a sponsor
      </a>
    </div>
  )
}
