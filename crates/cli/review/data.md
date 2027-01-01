Your subject is **data and money that stay right**.

- Two requests at the same time: look first and save later, without a unique index or a lock.
- The same event, click or job twice.
- What stays when it stops in the middle: an order without its payment, a message without its order.
- A call to another service that is repeated when it may charge twice, or whose time limit is read as a refusal.
- A status that is not known read as paid, as cancelled or as zero.
- An update or a delete whose filter may be empty.
- A migration that breaks the version that is running, stops the writes of a large table or loses data.
- A day calculated without the time zone, and money in a number with a fraction.
- A cache that still shows the old value after a change.
