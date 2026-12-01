use crate::index::extension_of;
use crate::model::{ChangeKind, DownloadAction, Rule, Source};

#[derive(Debug, Clone)]
pub struct RuleContext<'a> {
    pub source: Source,
    pub course_id: &'a str,
    pub relative_path: &'a str,
    pub filename: &'a str,
    pub size: Option<u64>,
    pub change_kind: ChangeKind,
}

/// Aplica reglas ordenadas por prioridad descendente. La primera que coincide
/// decide. Sin coincidencias, el documento se pregunta al usuario.
pub fn evaluate(rules: &[Rule], context: &RuleContext<'_>) -> DownloadAction {
    let mut ordered: Vec<&Rule> = rules.iter().filter(|rule| rule.enabled).collect();
    ordered.sort_by(|left, right| {
        right
            .priority
            .cmp(&left.priority)
            .then_with(|| right.created_at.cmp(&left.created_at))
    });
    ordered
        .into_iter()
        .find(|rule| matches(rule, context))
        .map(|rule| rule.action)
        .unwrap_or(DownloadAction::Ask)
}

fn matches(rule: &Rule, context: &RuleContext<'_>) -> bool {
    if rule
        .source
        .is_some_and(|source| source != context.source)
    {
        return false;
    }
    if rule
        .course_id
        .as_deref()
        .is_some_and(|course_id| !course_id.eq_ignore_ascii_case(context.course_id))
    {
        return false;
    }
    if rule.path_prefix.as_deref().is_some_and(|prefix| {
        !context
            .relative_path
            .to_lowercase()
            .starts_with(&prefix.trim().to_lowercase())
    }) {
        return false;
    }
    if rule.extension.as_deref().is_some_and(|extension| {
        extension_of(context.filename) != extension.trim().trim_start_matches('.').to_lowercase()
    }) {
        return false;
    }
    if rule.name_contains.as_deref().is_some_and(|needle| {
        !context
            .filename
            .to_lowercase()
            .contains(&needle.trim().to_lowercase())
    }) {
        return false;
    }
    if rule
        .min_size
        .is_some_and(|minimum| context.size.is_none_or(|size| size < minimum))
    {
        return false;
    }
    if rule
        .max_size
        .is_some_and(|maximum| context.size.is_some_and(|size| size > maximum))
    {
        return false;
    }
    if rule
        .change_kind
        .is_some_and(|change| change != context.change_kind)
    {
        return false;
    }
    true
}

/// Lista de extensiones bloqueadas separadas por comas, espacios o punto y coma.
pub fn is_blocked_extension(blocked: Option<&str>, filename: &str) -> bool {
    let Some(blocked) = blocked else {
        return false;
    };
    let extension = extension_of(filename);
    if extension.is_empty() {
        return false;
    }
    blocked
        .split([',', ';', ' ', '\n', '\t'])
        .map(|value| value.trim().trim_start_matches('.').to_lowercase())
        .filter(|value| !value.is_empty())
        .any(|value| value == extension)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: &str, priority: i64, action: DownloadAction) -> Rule {
        Rule {
            id: id.to_string(),
            priority,
            source: None,
            course_id: None,
            path_prefix: None,
            extension: None,
            name_contains: None,
            min_size: None,
            max_size: None,
            change_kind: None,
            action,
            enabled: true,
            created_at: "2026-01-01T00:00:00Z".to_string(),
        }
    }

    fn context<'a>(filename: &'a str, path: &'a str) -> RuleContext<'a> {
        RuleContext {
            source: Source::Ev,
            course_id: "course",
            relative_path: path,
            filename,
            size: Some(10),
            change_kind: ChangeKind::New,
        }
    }

    #[test]
    fn highest_priority_wins() {
        let mut first = rule("a", 1, DownloadAction::Ignore);
        first.extension = Some("pdf".to_string());
        let mut second = rule("b", 10, DownloadAction::AutoDownload);
        second.name_contains = Some("tema".to_string());
        let result = evaluate(&[first, second], &context("Tema1.pdf", "TAI/Tema1.pdf"));
        assert_eq!(result, DownloadAction::AutoDownload);
    }

    #[test]
    fn no_match_asks() {
        assert_eq!(
            evaluate(&[], &context("Tema1.pdf", "TAI/Tema1.pdf")),
            DownloadAction::Ask
        );
    }

    #[test]
    fn blocked_extensions_are_case_insensitive() {
        assert!(is_blocked_extension(Some("zip, .MP4"), "video.mp4"));
        assert!(!is_blocked_extension(Some("zip"), "Tema1.pdf"));
    }
}
