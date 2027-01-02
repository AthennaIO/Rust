import { ChannelError, lost, type ErrorBody } from './error.ts'
import { Listeners, type Stop } from './listeners.ts'
import { toClient, whisperOf, type Received, type Sent } from './protocol.ts'

/** How long a `request` waits for its answer. */
const ANSWER_WAIT = 10_000

export type ChannelKind = 'public' | 'private' | 'presence'

/** Where the channel is: outside, asking to enter, inside, or refused. */
export type ChannelStatus = 'left' | 'joining' | 'joined' | 'refused'

/** What a channel needs of its connection. */
export interface Line {
  /** Send now, or tell that there is no connection. */
  write(message: Sent): boolean
  leave(channel: Channel): void
}

interface Waiting {
  resolve: (data: unknown) => void
  reject: (error: ChannelError) => void
  timer: ReturnType<typeof setTimeout>
}

/** A group of connections with a name. */
export class Channel {
  /** The name, as `orders.7`. */
  readonly name: string
  readonly kind: ChannelKind
  readonly #line: Line
  readonly #events = new Map<string, Listeners<unknown>>()
  readonly #whispers = new Map<string, Listeners<unknown>>()
  readonly #errors = new Listeners<ChannelError>()
  readonly #changes = new Listeners<ChannelStatus>()
  readonly #waiting = new Map<number, Waiting>()
  #status: ChannelStatus = 'left'
  #error: ChannelError | null = null
  #lastId = 0

  constructor(name: string, kind: ChannelKind, line: Line) {
    this.name = name
    this.kind = kind
    this.#line = line
  }

  get status(): ChannelStatus {
    return this.#status
  }

  /** The name with the prefix of the protocol. */
  get wire(): string {
    return this.kind === 'public' ? this.name : `${this.kind}-${this.name}`
  }

  /** If nobody waits for anything of this channel. */
  get isIdle(): boolean {
    const maps = [this.#events, this.#whispers]
    const count = maps.flatMap(map => [...map.values()]).reduce((sum, each) => sum + each.size, 0)

    return count === 0 && this.#waiting.size === 0
  }

  /** Receive an event that the server sends. */
  on<T = unknown>(event: string, listener: (data: T) => void): Stop {
    return add(this.#events, event, listener)
  }

  /** Receive a message that another browser sent with `whisper()`. The server did not check it. */
  onWhisper<T = unknown>(event: string, listener: (data: T) => void): Stop {
    return add(this.#whispers, event, listener)
  }

  /** Know that the server refused the person, or a message of `send()`. */
  onError(listener: (error: ChannelError) => void): Stop {
    const stop = this.#errors.add(listener)

    // Who comes after the refusal knows it too.
    if (this.#status === 'refused' && this.#error) {
      listener(this.#error)
    }

    return stop
  }

  /** Know that the person entered or went out of the channel. */
  onStatus(listener: (status: ChannelStatus) => void): Stop {
    return this.#changes.add(listener)
  }

  /**
   * Send a message to the method of `.on()` in the server, without an answer. It is `false`,
   * and the message is dropped, while the person is not in the channel.
   */
  send(event: string, data: unknown = null): boolean {
    if (this.#status !== 'joined') {
      return false
    }

    return this.#line.write({ event: toClient(event), channel: this.wire, data })
  }

  /** Send a message to the other browsers in the channel, as “typing…”. */
  whisper(event: string, data: unknown = null): boolean {
    return this.send(event, data)
  }

  /**
   * Send a message and wait for what the method returned. It waits for the channel first, and
   * fails with a `ChannelError` when the server refuses it or does not answer in 10 seconds.
   */
  async request<T = unknown>(event: string, data: unknown = null): Promise<T> {
    await this.#joined()

    return new Promise<T>((resolve, reject) => {
      const id = ++this.#lastId
      const timer = setTimeout(() => {
        this.#waiting.delete(id)
        reject(lost('The server did not answer in time.'))
      }, ANSWER_WAIT)

      this.#waiting.set(id, { resolve: data => resolve(data as T), reject, timer })

      if (!this.#line.write({ event: toClient(event), channel: this.wire, data, id })) {
        this.#finish(id)?.reject(lost('The connection is closed.'))
      }
    })
  }

  /** Go out of the channel, for every part of the page that uses it. */
  leave(): void {
    this.#line.leave(this)
  }

  /** @internal */
  receive(message: Received): void {
    if (message.event === 'athenna:reply') {
      this.#answer(message.data as Answer)
      return
    }

    const whisper = whisperOf(message.event)

    if (whisper === null) {
      this.#events.get(message.event)?.emit(message.data)
    } else {
      this.#whispers.get(whisper)?.emit(message.data)
    }
  }

  /** @internal */
  change(status: ChannelStatus): void {
    if (this.#status === status) {
      return
    }

    this.#status = status

    if (status !== 'joined') {
      this.#drop()
    }

    this.#changes.emit(status)
  }

  /** @internal */
  refuse(error: ChannelError): void {
    this.#error = error
    this.change('refused')
    this.#errors.emit(error)
  }

  #joined(): Promise<void> {
    if (this.#status === 'joined') {
      return Promise.resolve()
    }

    return new Promise((resolve, reject) => {
      const done = (error?: ChannelError) => {
        clearTimeout(timer)
        stop()

        if (error) {
          reject(error)
        } else {
          resolve()
        }
      }
      const timer = setTimeout(() => done(lost('The channel did not open in time.')), ANSWER_WAIT)
      const stop = this.onStatus(status => {
        if (status === 'joined') {
          done()
        } else if (status === 'refused') {
          done(this.#error ?? undefined)
        }
      })

      if (this.#status === 'refused') {
        done(this.#error ?? undefined)
      }
    })
  }

  #answer(answer: Answer): void {
    const error = answer.error && new ChannelError(answer.error)
    const waiting = typeof answer.id === 'number' ? this.#finish(answer.id) : undefined

    if (waiting) {
      if (error) {
        waiting.reject(error)
      } else {
        waiting.resolve(answer.data)
      }
    } else if (error) {
      this.#errors.emit(error)
    }
  }

  #finish(id: number): Waiting | undefined {
    const waiting = this.#waiting.get(id)

    clearTimeout(waiting?.timer)
    this.#waiting.delete(id)

    return waiting
  }

  /** The messages that wait will have no answer in another connection. */
  #drop(): void {
    for (const id of [...this.#waiting.keys()]) {
      this.#finish(id)?.reject(lost('The connection closed before the answer.'))
    }
  }
}

interface Answer {
  id: number | null
  data?: unknown
  error?: ErrorBody
}

function add<T>(map: Map<string, Listeners<unknown>>, event: string, call: (data: T) => void) {
  const listeners = map.get(event) ?? new Listeners<unknown>()

  map.set(event, listeners)

  return listeners.add(data => call(data as T))
}
