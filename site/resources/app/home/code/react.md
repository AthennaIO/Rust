```rust
async fn home(ctx: Context) -> Result<Response> {
    let url = ctx.request.base_url();
    let props = json!({ "name": "Ana" });
    let element = React::render("createApp", (url, &props)).await?;

    let data = json!({
        "element": element,
        "props": props.to_string()
    });

    ctx.response.view("index", data).await
}
```
