import { Channel, type ChannelStatus, type Line } from './channel.ts'
import { Listeners, type Stop } from './listeners.ts'
import type { Received } from './protocol.ts'

/** A person in a presence channel, with what the server shows of them. */
export interface Member<T = unknown> {
  id: string
  info: T
}

interface Succeeded {
  presence: { hash: Record<string, unknown> }
}

interface Changed {
  user_id: string
  user_info?: unknown
}

/** A channel that shows who is in it. */
export class PresenceChannel<T = unknown> extends Channel {
  readonly #here = new Listeners<Member<T>[]>()
  readonly #joins = new Listeners<Member<T>>()
  readonly #leaves = new Listeners<Member<T>>()
  #members: Member<T>[] = []

  constructor(name: string, line: Line) {
    super(name, 'presence', line)
  }

  /** Who is in the channel now, each person once. A new list comes with each change. */
  get members(): readonly Member<T>[] {
    return this.#members
  }

  override get isIdle(): boolean {
    return super.isIdle && this.#here.size + this.#joins.size + this.#leaves.size === 0
  }

  /** Receive everyone who is in the channel, now and each time that the list changes. */
  onHere(listener: (members: readonly Member<T>[]) => void): Stop {
    const stop = this.#here.add(listener)

    if (this.status === 'joined') {
      listener(this.#members)
    }

    return stop
  }

  /** Know who came. Another tab of the same person does not count. */
  onJoin(listener: (member: Member<T>) => void): Stop {
    return this.#joins.add(listener)
  }

  /** Know who left, with their last tab. */
  onLeave(listener: (member: Member<T>) => void): Stop {
    return this.#leaves.add(listener)
  }

  /** @internal */
  override receive(message: Received): void {
    switch (message.event) {
      case 'pusher_internal:subscription_succeeded': {
        const { hash } = (message.data as Succeeded).presence

        this.#set(Object.entries(hash).map(([id, info]) => ({ id, info: info as T })))
        break
      }
      case 'pusher_internal:member_added': {
        const { user_id: id, user_info: info } = message.data as Changed
        const member = { id, info: info as T }

        this.#set([...this.#members.filter(each => each.id !== id), member])
        this.#joins.emit(member)
        break
      }
      case 'pusher_internal:member_removed': {
        const { user_id: id } = message.data as Changed
        const member = this.#members.find(each => each.id === id)

        this.#set(this.#members.filter(each => each.id !== id))

        if (member) {
          this.#leaves.emit(member)
        }
        break
      }
      default:
        super.receive(message)
    }
  }

  /** @internal */
  override change(status: ChannelStatus): void {
    super.change(status)

    // While the connection is down, the last list stays, so the page does not blink.
    if (status === 'left' || status === 'refused') {
      this.#set([])
    }
  }

  #set(members: Member<T>[]): void {
    this.#members = members
    this.#here.emit(members)
  }
}
