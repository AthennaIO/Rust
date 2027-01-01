# Cache

## When to use it

- **Do:** when the same answer is read many times, is slow to get, and may be a bit old.
- **Not when:** the query only needs an index, or the value must be right now, as a balance, the stock or a permission.

Before you write it, say how old the value may be. That is its `ttl`.

## What goes wrong

| The problem | Do |
| --- | --- |
| A person sees the data of another | Put the owner in the key: `orders:{user_id}` |
| Two applications use the same key | Give each store a prefix, with the application and the environment |
| The value is old after a change | Delete the key after the commit, and keep a short `ttl` for when that fails |
| An error is kept as if it were the answer | Keep only what worked. `remember()` keeps nothing when the function fails |
| "Does not exist" is kept for an hour | Keep it for a few seconds, or not at all |
| The key expires and everybody calculates it together | `remember()` runs it once in each program. For many servers, use a lock |
| Everything expires at the same time | Add a bit of chance to each `ttl` |
| One key receives all the reads | Keep it in the memory of the program too, for a few seconds |
| The cache is down | The application still works, only slower. Never keep there what you cannot lose |

## Before Redis

With one server, the cache in memory is enough. Use Redis when two servers need the same value, the same lock or the same counter.

## Read more

- `athenna guide cache/cache#cache-usage`
- `athenna guide cache/cache#atomic-locks`
- `athenna guide cache/cache#redis`
- `athenna guide http/responses#cache-headers`, for the cache of the browser
