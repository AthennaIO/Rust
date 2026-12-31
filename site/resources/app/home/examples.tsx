import type { ComponentProps } from 'react'
import { iconOf } from '../docs/icons'
import { Glyph } from '../shared/glyph'
import Cache from './code/cache.md'
import Controller from './code/controller.md'
import React from './code/react.md'
import Storage from './code/storage.md'
import Test from './code/test.md'
import Validate from './code/validate.md'

const EXAMPLES = [
  {
    tab: 'Controllers',
    Code: Controller,
    title: 'A route points to a method',
    text: 'Parameters arrive with their type, and an error becomes a response with its status.',
    link: 'Controllers',
    url: '/docs/controllers'
  },
  {
    tab: 'Validation',
    Code: Validate,
    title: 'Describe the data once',
    text: 'Every problem comes back at once, each with the path of its field. The same struct documents your API.',
    link: 'Validation',
    url: '/docs/validation'
  },
  {
    tab: 'React',
    Code: React,
    title: 'React, rendered in the server',
    text: 'The page arrives with its content, then React takes over in the browser.',
    link: 'Server-side rendering',
    url: '/docs/asset-bundling#server-side-rendering'
  },
  {
    tab: 'Storage',
    Code: Storage,
    title: 'Move files without rewriting',
    text: 'Change the disk in the configuration. The code that reads and writes stays the same.',
    link: 'File Storage',
    url: '/docs/file-storage'
  },
  {
    tab: 'Cache',
    Code: Cache,
    title: 'Keep the slow answers',
    text: 'Start in memory and go to Redis when you have more than one server.',
    link: 'Cache',
    url: '/docs/cache'
  },
  {
    tab: 'Tests',
    Code: Test,
    title: 'Test the real route',
    text: 'The request goes through the middleware, the validation and the handler, in the same process.',
    link: 'HTTP Tests',
    url: '/docs/http-tests'
  }
]

const components = {
  pre: ({ lang: _, ...props }: ComponentProps<'pre'>) => <pre {...props} tabIndex={0} />
}

export function Examples() {
  return (
    <section className="sec next">
      <div className="in">
        <h2>
          Short code that says
          <br />
          what it does
        </h2>
        <div className="tabs" role="tablist" aria-label="Examples">
          <span className="ind" aria-hidden="true" />
          {EXAMPLES.map(({ tab, url }, index) => (
            <button
              key={tab}
              type="button"
              role="tab"
              id={`tab-${index}`}
              aria-controls={`example-${index}`}
              aria-selected={index === 0}
              tabIndex={index ? -1 : undefined}
            >
              <Glyph of={iconOf(url.replace(/^.docs.|#.*$/g, ''))} />
              {tab}
            </button>
          ))}
        </div>
        <div className="shows">
          {EXAMPLES.map(({ tab, Code, title, text, link, url }, index) => (
            <div
              key={tab}
              className={index ? undefined : 'on'}
              role="tabpanel"
              id={`example-${index}`}
              aria-labelledby={`tab-${index}`}
              aria-hidden={index ? true : undefined}
            >
              <Code components={components} />
              <aside>
                <h3>{title}</h3>
                <p>{text}</p>
                <a className="more" href={url}>
                  {link}
                </a>
              </aside>
            </div>
          ))}
        </div>
      </div>
    </section>
  )
}
