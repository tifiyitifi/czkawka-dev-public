use super::{general_section, heading, paragraph, tab};
use crate::{HelpBlock, HelpSection, HelpTab, flk};

fn issue_blocks(issues: Vec<(String, Vec<String>)>) -> Vec<HelpBlock> {
    let mut blocks = vec![paragraph(flk!("help_known_issues_intro"))];
    for (index, (title, bodies)) in issues.into_iter().enumerate() {
        let number = index + 1;
        blocks.push(heading(flk!("help_known_issues_issue_heading", index = number, title = title)));
        blocks.extend(bodies.into_iter().map(paragraph));
    }
    blocks
}

fn known_issues() -> HelpTab {
    let issues = vec![
        (
            flk!("help_known_issues_session_heading"),
            vec![
                flk!("help_known_issues_session_body"),
                flk!("help_known_issues_scope_body"),
                flk!("help_known_issues_storage_body"),
                flk!("help_known_issues_other_tools_body"),
            ],
        ),
        (
            flk!("help_known_issues_deletion_heading"),
            vec![
                flk!("help_known_issues_deletion_body"),
                flk!("help_known_issues_deletion_recovery_body"),
                flk!("help_known_issues_deletion_freeze_body"),
            ],
        ),
        (
            flk!("help_known_issues_archive_heading"),
            vec![
                flk!("help_known_issues_archive_conversion_body"),
                flk!("help_known_issues_archive_settings_body"),
                flk!("help_known_issues_archive_storage_body"),
                flk!("help_known_issues_archive_limits_body"),
            ],
        ),
        (flk!("help_known_issues_anchor_heading"), vec![flk!("help_known_issues_anchor_body")]),
    ];
    tab(flk!("help_tab_known_issues"), issue_blocks(issues))
}

pub(super) fn section() -> HelpSection {
    general_section(flk!("help_section_known_issues"), vec![known_issues()])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HelpBlockKind;

    #[test]
    fn issues_are_numbered_in_order() {
        fn plain(text: &str) -> String {
            // Fluent wraps placeables in bidi isolation marks.
            text.replace(['\u{2068}', '\u{2069}'], "")
        }

        let blocks = issue_blocks(vec![("First".to_string(), vec!["body one".to_string()]), ("Second".to_string(), vec![])]);

        let headings = blocks
            .iter()
            .filter(|block| matches!(block.kind, HelpBlockKind::Heading))
            .map(|block| plain(&block.text))
            .collect::<Vec<_>>();

        assert_eq!(headings, vec!["1. First", "2. Second"]);
    }
}
