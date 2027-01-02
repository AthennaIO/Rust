import { spawn, type ChildProcess } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'

const program = new URL('../../../target/debug/examples/channels', import.meta.url).pathname

/** The example `channels` of `crates/websocket`, in a port of this computer. */
export class Server {
  readonly port: number
  #process: ChildProcess | null = null

  constructor(port: number) {
    this.port = port
  }

  get url() {
    return `http://127.0.0.1:${this.port}/websocket`
  }

  async start() {
    this.#process = spawn(program, {
      env: { ...process.env, PORT: String(this.port) },
      stdio: ['ignore', 'pipe', 'inherit']
    })

    for await (const line of createInterface({ input: this.#process.stdout! })) {
      if (line === 'ready') {
        this.#process.stdout!.resume()
        return
      }
    }

    throw new Error('The server did not start.')
  }

  async stop(signal: NodeJS.Signals = 'SIGINT') {
    const running = this.#process

    this.#process = null

    if (running) {
      running.kill(signal)
      await once(running, 'exit')
    }
  }

  async disconnect(user: string) {
    await fetch(`http://127.0.0.1:${this.port}/disconnect/${user}`, { method: 'POST' })
  }

  async send(channel: string, event: string, data: object, id?: string | null) {
    const response = await fetch(`http://127.0.0.1:${this.port}/send/${channel}/${event}`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', ...(id ? { 'X-Socket-ID': id } : {}) },
      body: JSON.stringify(data)
    })

    if (!response.ok) {
      throw new Error(await response.text())
    }
  }
}

/** Wait until something is true. */
export async function until(check: () => boolean, what = 'it') {
  const end = Date.now() + 8000

  while (!check()) {
    if (Date.now() > end) {
      throw new Error(`Waited too long for ${what}.`)
    }

    await new Promise(resolve => setTimeout(resolve, 10))
  }
}
