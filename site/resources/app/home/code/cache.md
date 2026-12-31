```rust
Cache::set("guide:intro", "Hello Ana").ttl(10.minutes()).await?;

let intro = Cache::get::<String>("guide:intro").await?;
```
