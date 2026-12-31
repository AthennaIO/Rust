import mdx from '@mdx-js/rollup'
import remarkGfm from 'remark-gfm'
import { defineConfig } from 'vite'
import athenna from '@athenna/vite/plugins/client'
import { rehypeGuide, remarkGuide } from './resources/markdown.js'

export default defineConfig({
  plugins: [
    // A `.md` is Markdown, so `{` and `<` are text. Only a `.mdx` has components.
    {
      enforce: 'pre',
      ...mdx({ remarkPlugins: [remarkGfm, remarkGuide], rehypePlugins: [rehypeGuide] })
    },
    athenna({
      entrypoints: ['home', 'docs'].flatMap(page => [
        `resources/browser/${page}.css`,
        `resources/browser/${page}.js`
      ]),
      ssrEntrypoints: ['resources/app/pages.tsx'],
      reload: [
        'resources/views/**/*.edge',
        'resources/app/**/*.tsx',
        '../crates/*/guide/*',
        '../guide/*'
      ]
    })
  ],
  // The pages of the guide are out of this folder, where there is no React.
  resolve: { dedupe: ['react'] },
  server: { fs: { allow: ['..'] } }
})
