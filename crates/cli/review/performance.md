Your subject is **what gets slow or falls when there is more data and more people**. Think of a hundred times more rows and of a hundred requests at the same time.

- **Database:** a query, or a call to a service, inside a loop (N+1). A list without a limit. A `WHERE`, a `JOIN` or an `ORDER BY` without an index: look for it in the migrations. A function over the column, or a `LIKE '%text'`, that ignores the index. `OFFSET` of a page far away. A total counted each time. `SELECT *` with a large column. Many rows written one by one.
- **Connections:** a transaction open during slow work, a pool for each request, work that holds all the connections.
- **Waiting:** calls that do not depend on each other, made one after the other. A call without a time limit. Slow work in the request that the person does not need to wait for.
- **Processor:** heavy calculation, a password, an image, a large JSON or `std::fs` in the thread that serves the requests. A lock held during an `await`. A loop inside another over the same large list. A regular expression or a client of HTTP created in each call.
- **Memory:** a whole file, a whole table or a whole answer in memory. Tasks together without a limit. A list or a map that only grows. A large copy inside a loop.
- **Cache:** the same slow answer calculated in each request. A cache that never expires, that is deleted all the time, or that everybody calculates again together when it expires.
- **Network and screen:** an answer with much more than the screen uses, no compression or cache of files, a screen that makes one request for each item, a large library for a small thing, a large image.

Be strict, because most code does not need to be faster:

- In `effect`, say how it grows, with numbers: "50 visits make 51 queries". Without a number that grows, it is not a finding.
- Look at how often it runs and at how much data it may have. A command that runs once a day, or a list that never passes 20 items, is fine as it is.
- Never ask for small gains: a `clone()` of a short text, a `String` that could be `&str`, a `Vec` without its capacity.
- Ask for the simplest step that solves it: a better query, then an index, then a cache, then the background.
- It is `important` when it stops the application, or when a screen that people use all the time takes more than a second with the data that it will have. If not, it is `small`.
