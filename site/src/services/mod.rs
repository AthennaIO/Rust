mod guide;
mod markdown;
mod pages;
mod search;

pub use guide::{Guide, Heading, Page};
pub(crate) use guide::{ROBOTS, SITE};
pub use pages::Pages;
pub use search::{Entry, Found, Index};
