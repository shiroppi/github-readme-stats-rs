//! Upstream GitHub GraphQL/REST and `WakaTime` fetchers plus PAT rotation retryer.

pub(crate) mod gist;
pub(crate) mod http;
pub(crate) mod repo;
pub(crate) mod retryer;
pub(crate) mod stats;
pub(crate) mod status;
pub(crate) mod top_languages;
pub(crate) mod wakatime;
