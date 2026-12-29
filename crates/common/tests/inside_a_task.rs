//! The `async` helpers, called from the method of a service, inside a task that may move
//! between threads. It is how a server runs each request.
//!
//! What matters here is that it compiles. If a helper takes an `AsyncFnMut`, the compiler
//! refuses all of this file with "implementation of `Send` is not general enough".

use athenna_common::prelude::*;

struct UserService {
    prefix: String,
}

impl UserService {
    async fn find(&self, id: u32) -> Result<String> {
        sleep(1.milliseconds()).await;

        Ok(format!("{}{id}", self.prefix))
    }

    async fn borrowed(&self, ids: &[u32]) -> Result<Vec<String>> {
        ids.iter()
            .concurrently(async |id| self.find(*id).await)
            .await
    }

    async fn with_limit(&self, ids: Vec<u32>) -> Result<Vec<String>> {
        ids.concurrently_with_limit(2, |id| async move { self.find(id).await })
            .await
    }

    async fn with_position(&self, ids: &[u32]) -> Result<Vec<String>> {
        ids.iter()
            .enumerate()
            .concurrently(async |(position, id)| {
                let other: u32 = "1".parse()?;

                Ok(format!("{position}{}", self.find(id + other).await?))
            })
            .await
    }

    async fn retried(&self, id: &u32) -> Result<String> {
        Retry::build()
            .when_error(|error| error.status == 503 && !self.prefix.is_empty())
            .retry(async || self.find(*id).await)
            .await
    }

    async fn limited(&self, id: &u32) -> Result<String> {
        Timeout::when(self.find(*id))
            .after(5.seconds())
            .on_timeout(|| self.prefix.clone())
            .on_error(|error| error.message.clone())
            .race()
            .await
    }

    async fn waited(&self, id: &u32) {
        sleep_while(1.milliseconds(), async || self.find(*id).await.is_err()).await;
    }

    async fn everything(&self, ids: &[u32]) -> Result<Vec<String>> {
        let mut names = self.borrowed(ids).await?;

        names.extend(self.with_limit(ids.to_vec()).await?);
        names.extend(self.with_position(ids).await?);
        self.waited(&ids[0]).await;

        let nested = ids
            .iter()
            .concurrently(async |id| Ok(self.retried(id).await? + &self.limited(id).await?))
            .await?;

        names.extend(nested);

        Ok(names)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_helper_works_inside_a_task() {
    let service = UserService {
        prefix: "u".to_string(),
    };
    let task = tokio::spawn(async move { service.everything(&[3, 1]).await });

    assert_eq!(
        task.await.unwrap().unwrap(),
        ["u3", "u1", "u3", "u1", "0u4", "1u2", "u3u3", "u1u1"]
    );
}
