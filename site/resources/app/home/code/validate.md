```rust
#[derive(Debug, Validate)]
pub struct CreateUser {
    #[validate(trim, min_length(2), max_length(60))]
    pub name: String,

    #[validate(email)]
    pub email: String,

    #[validate(min(18))]
    pub age: Option<u8>,
}

let data = json!({
    "name": " Ana ",
    "email": "ana@example.com"
});

let user = CreateUser::validate(data).await?;
```
