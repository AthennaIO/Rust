use futures_util::stream::{FuturesUnordered, StreamExt};

use crate::Result;

/// Run an `async` function for many items at the same time.
///
/// It works with everything that a `for` accepts: a `Vec`, a map or an iterator.
///
/// # Examples
///
/// ```
/// use athenna_common::prelude::*;
///
/// # async fn find_name(id: u32) -> Result<String> { Ok(format!("User {id}")) }
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<()> {
/// let ids = vec![3, 1, 2];
/// let names = ids.concurrently(async |id| find_name(id).await).await?;
///
/// assert_eq!(names, ["User 3", "User 1", "User 2"]);
/// # Ok(())
/// # }
/// ```
pub trait Concurrently: IntoIterator + Sized {
    /// Run the function for each item, all together, and wait for the end of all.
    ///
    /// The results are in the order of the items, no matter which one ends first.
    ///
    /// - `ids.concurrently(...)` uses the list up. To use it again later, write
    ///   `ids.iter().concurrently(...)`.
    /// - For the position of each item, write `ids.iter().enumerate().concurrently(...)`.
    /// - For a list that may be large, use
    ///   [`concurrently_with_limit`](Concurrently::concurrently_with_limit).
    ///
    /// It is for work that waits, such as queries and requests. It does not make a heavy
    /// calculation faster, because everything runs in the same thread.
    ///
    /// # Errors
    ///
    /// Returns the first error that happens, and cancels the items that are still
    /// running. To continue in spite of the errors, return them as a value:
    /// `Ok(find(id).await.ok())`.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    ///
    /// # async fn save(position: usize, name: &str) -> Result<()> { Ok(()) }
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<()> {
    /// let names = vec!["Ana", "Bia"];
    ///
    /// names
    ///     .iter()
    ///     .enumerate()
    ///     .concurrently(async |(position, name)| save(position, name).await)
    ///     .await?;
    /// # Ok(())
    /// # }
    /// ```
    fn concurrently<T, Task>(
        self,
        run: impl FnMut(Self::Item) -> Task,
    ) -> impl Future<Output = Result<Vec<T>>>
    where
        Task: Future<Output = Result<T>>,
    {
        run_all(self, usize::MAX, run)
    }

    /// Do the same as [`concurrently`](Concurrently::concurrently), with only some items
    /// running at the same time.
    ///
    /// The next item starts when another one ends. After an error, the items that did not
    /// start never do. A limit of 0 is the same as 1.
    ///
    /// # Errors
    ///
    /// Returns the first error that happens, and cancels the items that are still
    /// running.
    ///
    /// # Examples
    ///
    /// ```
    /// use athenna_common::prelude::*;
    ///
    /// # async fn send_email(id: u32) -> Result<()> { Ok(()) }
    /// # #[tokio::main(flavor = "current_thread")]
    /// # async fn main() -> Result<()> {
    /// let ids = 1..=5_000;
    ///
    /// ids.concurrently_with_limit(20, async |id| send_email(id).await).await?;
    /// # Ok(())
    /// # }
    /// ```
    fn concurrently_with_limit<T, Task>(
        self,
        limit: usize,
        run: impl FnMut(Self::Item) -> Task,
    ) -> impl Future<Output = Result<Vec<T>>>
    where
        Task: Future<Output = Result<T>>,
    {
        run_all(self, limit.max(1), run)
    }
}

impl<Items: IntoIterator> Concurrently for Items {}

// The function is `FnMut() -> Future`, and not `AsyncFnMut`: with the second, the compiler
// refuses to call it inside a request, saying that "`Send` is not general enough".
async fn run_all<Items, T, Task>(
    items: Items,
    limit: usize,
    mut run: impl FnMut(Items::Item) -> Task,
) -> Result<Vec<T>>
where
    Items: IntoIterator,
    Task: Future<Output = Result<T>>,
{
    let mut items = items.into_iter().enumerate().fuse();
    let mut running = FuturesUnordered::new();
    let mut results = Vec::new();

    loop {
        while running.len() < limit {
            let Some((position, item)) = items.next() else {
                break;
            };
            let task = run(item);

            running.push(async move { (position, task.await) });
        }

        match running.next().await {
            Some((position, result)) => results.push((position, result?)),
            None => break,
        }
    }

    results.sort_unstable_by_key(|(position, _)| *position);

    Ok(results.into_iter().map(|(_, result)| result).collect())
}
