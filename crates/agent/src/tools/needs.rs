//! What a tool asks of the role of the person (ADR-0096). A tool their role does not allow is not
//! offered, and the policy refuses it whatever the rules say.

use bragnan_core::access::{Capabilities, Capability};

use Capability::{
    Automations, Browser, Cards, Code, CodeOnline, Connect, DeepResearch, Media, OwnModels, Payments,
    Publish, Workshop, Write,
};

/// Every capability `tool` needs; none for one that only reads what is theirs.
pub fn needs(tool: &str) -> &'static [Capability] {
    match tool {
        "remember"
        | "write_file"
        | super::tidy_files::ARRANGE_FILES
        | "comment_file"
        | "write_office_file"
        | "forget_memory"
        | crate::erase::DELETE_REQUESTS
        | super::things::DELETE
        | "rename_topic"
        | super::memory::INSTRUCT
        | "save_person"
        | "create_task"
        | "update_task"
        | "delete_task"
        | "save_rows"
        | "delete_rows"
        | "change_table"
        | "copy_data"
        | "change_page"
        | "change_page_data"
        | "change_space"
        | "change_space_people"
        | "create_reminder"
        | "cancel_reminder"
        | "save_skill"
        | "add_pack"
        | "improve_skill"
        | "skill_catalog_install"
        | "app_catalog_install"
        | "create_credential"
        | "confirm_credential"
        | "calendar_create_event"
        | "calendar_move_event"
        | "calendar_delete_event" => &[Write],
        "app_draft_write" | "app_draft_build" | "app_draft_install" => &[Write, Code],
        "app_from_answer" => &[Write],
        "app_page_connect" => &[Connect],
        "app_draft_publish" | "skill_publish" => &[Publish],
        "create_automation"
        | "change_automation"
        | "set_morning_brief"
        | "take_task"
        | "set_goal"
        | "change_goal"
        | super::finish_later::FINISH_LATER => &[Automations],
        "list_service_events" => &[Automations, Connect],
        "research_mode" => &[DeepResearch],
        "create_automation_script" | "update_automation_script" | "test_automation_script" => {
            &[Automations, Code]
        }
        "run_code" | "run_skill_script" => &[Code],
        "run_code_online" => &[Code, CodeOnline],
        "workshop_run_online" | "workshop_install" => &[Workshop, CodeOnline],
        "train_model" | "ask_trained_model" | "trainings" | "train_robot" => &[Workshop],
        // A model of one's own, on the account of the instance.
        "teach_model" => &[OwnModels],
        "card_issue" => &[Cards, Payments],
        "call_api" | super::phone::CALL | super::meetings::JOIN => &[Connect],
        // The person's old server, and what comes from it (ADR-0181).
        "old_server_look" | "old_server_change" | "old_server_ask" | "old_server_leave" => &[Connect],
        "old_server_fetch" => &[Connect, Write],
        "list_mcp_servers" | "connect_mcp_server" | "update_mcp_server" | "check_mcp_server"
        | "remove_mcp_server" => &[Connect],
        // Reading a page without the browser is still reaching websites.
        "web_read" => &[Browser],
        "create_image" | "create_video" | "create_audio" => &[Media],
        _ => match tool.split_once('_').map(|(family, _)| family) {
            Some("browser") => &[Browser],
            Some("workshop") => &[Workshop],
            Some("mail" | "drive" | "api" | "github" | "addresses" | "computer" | "my") => &[Connect],
            _ => &[],
        },
    }
}

/// The first capability `tool` needs that `has` does not hold.
pub fn missing(tool: &str, has: Capabilities) -> Option<Capability> {
    needs(tool).iter().copied().find(|c| !has.has(*c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tool_needs_all_of_its_capabilities() {
        let code: Capabilities = [Code].into_iter().collect();
        assert_eq!(missing("run_code", code), None);
        assert_eq!(missing("run_code_online", code), Some(CodeOnline));
        assert_eq!(missing("browser_open", code), Some(Browser));
        assert_eq!(missing("computer_run", code), Some(Connect));
        assert_eq!(missing("read_file", Capabilities::default()), None);
        assert_eq!(missing("show_in_app", Capabilities::default()), None);
    }
}
