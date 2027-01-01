//! Which apps can be heard now, for the page where they're chosen. It only reads Windows' list: nothing is recorded.
use crate::sources::Small;
use anyhow::Result;
use xove_core::apps::App;

pub struct AppHeard {
    pub app: App,
    pub icon: Option<Small>,
}

/// Each app once, in no order, and never Xovê. Windows may take long to answer: it's asked on a thread that can wait.
pub fn apps_heard() -> Result<Vec<AppHeard>> {
    Ok(Vec::new())
}
