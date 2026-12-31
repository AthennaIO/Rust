```rust
let disk = Storage::disk("s3")?;

disk.put("guide/intro.txt", "Hello Ana").await?;

let text = disk.get("guide/intro.txt").await?;
```
