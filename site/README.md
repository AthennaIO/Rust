# The website of Athenna

The home and the documentation of [rust.athenna.io](https://rust.athenna.io): an Athenna
application that turns the guides of `crates/*/guide/` into pages for people and Markdown
for agents.

Run every command in this folder. The pages are written in a build that needs Node.js, and
the server only reads them:

```shell
npm ci
npm run build               # the scripts, the styles and the React pages
cargo run -- docs:build     # every page, into `build/site`
cargo run -- serve          # http://localhost:3000
```

While you write, Vite reloads the browser on each change of a guide, a page or a style:

```shell
npm run dev
cargo run -- serve          # in another terminal
```

| Address | What it answers |
| --- | --- |
| `/docs/routing` | The page, or its Markdown for who asks for `text/markdown` |
| `/docs/routing.md` | The Markdown of the page |
| `/llms.txt`, `/llms-full.txt` | The index of the guide, and all of it in one file |
| `/search?q=rate+limit` | The sections that have every word, as JSON |

`docs:build` fails when a link goes nowhere or an image is missing. In production, set
`APP_URL=https://rust.athenna.io`: the server only answers its own host.
