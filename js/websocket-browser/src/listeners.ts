/** Stops the function from being called. */
export type Stop = () => void

/** The functions that wait for something, called in the order that they came. */
export class Listeners<T> {
  readonly #all = new Set<{ call: (value: T) => void }>()

  get size(): number {
    return this.#all.size
  }

  add(call: (value: T) => void): Stop {
    // An object of its own, so the same function may be added twice.
    const listener = { call }

    this.#all.add(listener)

    return () => {
      this.#all.delete(listener)
    }
  }

  emit(value: T): void {
    for (const listener of [...this.#all]) {
      try {
        listener.call(value)
      } catch (error) {
        // One that fails does not hold the others, and the page still sees its error.
        queueMicrotask(() => {
          throw error
        })
      }
    }
  }
}
