//! A conversation about one automation (ADR-0187): the person asked from its screen for something to be repaired or changed. They
//! never say which one, nor what went wrong: the assistant is told here, and has what it needs at hand.

use bragnan_core::error::Error;
use bragnan_db::{Tx, db_err, sqlx};
use uuid::Uuid;

use crate::tools::automation_changes::{CHANGE_AUTOMATION, READ_AUTOMATION};
use crate::tools::automation_scripts::{TEST, UPDATE};
use crate::tools::automations::SET_BRIEF;

/// Offered from the start: nothing has to be looked for.
pub const TOOLS: [&str; 5] = [READ_AUTOMATION, CHANGE_AUTOMATION, UPDATE, TEST, SET_BRIEF];

/// The automation this conversation is about, while it is there.
pub async fn of_conversation(tx: &mut Tx, conversation: Uuid) -> Result<Option<Uuid>, Error> {
    sqlx::query_scalar(
        "SELECT a.id FROM conversations c JOIN automations a ON a.id = c.automation_id
         WHERE c.id = $1 AND a.user_id = app_user()",
    )
    .bind(conversation)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_err)
}

/// What the assistant is told. Its name and its runs are not here: they are data, which `read_automation` gives.
pub fn guide(automation: Uuid) -> String {
    format!(
        "\nThe user started this conversation from the screen of one of their automations, automation_id {automation}: what \
         they ask is about it, even when they do not name it. Before you answer, read it with {READ_AUTOMATION}: its \
         settings and its last runs, with their errors. To repair it, find first why it failed, in what the runs say. Then \
         make the smallest change that does what they ask: {CHANGE_AUTOMATION} for its request, its time, its pause or the rules of how you do your part, \
         {UPDATE} for the code of a program (try it with {TEST} when you can), {SET_BRIEF} for the morning brief. The user is \
         shown each change and decides: call the tool, do not ask in words first. When the cause is elsewhere (a service that \
         is not connected, a site that refuses, a list that was deleted), change nothing: say so, and what to do. When there \
         is nothing to repair, say it. End with what changed, in one or two sentences."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_names_its_tools_and_they_exist() {
        let said = guide(Uuid::nil());
        for tool in TOOLS {
            assert!(said.contains(tool), "{tool}");
        }
    }
}
