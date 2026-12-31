// What Rust renders: `React::render("docs", [props])`.
import { Docs, type DocsProps } from './docs/docs'
import { Home, type HomeProps } from './home/home'
import { Missing } from './docs/missing'

export const home = (props: HomeProps) => <Home {...props} />

export const docs = (props: DocsProps) => <Docs {...props} />

export const missing = () => <Missing />
