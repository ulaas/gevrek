//! The message bus from threads that wait. zbus is only async: what a
//! thread of the shell asks of the bus is asked in `zbus::block_on`, which
//! runs the connections made in it on that thread while it waits (and on
//! a helper thread of zbus's own while it does not).

use futures_util::StreamExt as _;
use std::num::NonZeroUsize;

/// The messages that match a rule, one by one, each waited for.
pub struct Messages(zbus::MessageStream);

impl Messages {
    /// The messages on `connection` that match `rule`, at most `queued`
    /// of them kept while they are not taken.
    pub fn for_match_rule(
        rule: zbus::Result<zbus::MatchRule<'static>>,
        connection: &zbus::Connection,
        queued: usize,
    ) -> zbus::Result<Self> {
        let rule = rule?;
        let stream = zbus::block_on(zbus::MessageStream::for_match_rule(
            rule,
            connection,
            NonZeroUsize::new(queued),
        ))?;
        Ok(Self(stream))
    }
}

impl Iterator for Messages {
    type Item = zbus::Result<zbus::Message>;

    fn next(&mut self) -> Option<Self::Item> {
        zbus::block_on(self.0.next())
    }
}
