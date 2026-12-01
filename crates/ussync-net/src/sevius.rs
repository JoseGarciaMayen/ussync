//! Cliente de SEVIUS para la información docente.

use std::path::Path;

use scraper::{Html, Selector};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeviusSubject {
    pub code: String,
    pub name: String,
    pub center: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TeachingDocument {
    pub kind: String,
    pub value: String,
    pub label: String,
    pub year: String,
    pub program: String,
}

#[derive(Debug, thiserror::Error)]
pub enum SeviusError {
    #[error("SEVIUS no está disponible (HTTP {0})")]
    Http(u16),
    #[error("SEVIUS no muestra las asignaturas: {0}")]
    Unsupported(String),
    #[error("SEVIUS ha cambiado el formato de los grupos")]
    GroupsChanged,
    #[error("error de red: {0}")]
    Network(String),
    #[error("error de E/S: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, SeviusError>;

const SEVIUS_ENDPOINT: &str = "https://sevius4.us.es/index.php?PyP=LISTA";

#[derive(Debug, Clone)]
pub struct SeviusClient {
    http: reqwest::Client,
}

impl Default for SeviusClient {
    fn default() -> Self {
        Self::new()
    }
}

impl SeviusClient {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .user_agent("USSync Desktop")
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { http }
    }

    async fn page(&self, form: &[(&str, &str)]) -> Result<String> {
        let response = self
            .http
            .post(SEVIUS_ENDPOINT)
            .form(form)
            .send()
            .await
            .map_err(|error| SeviusError::Network(error.to_string()))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(SeviusError::Http(status));
        }
        response
            .text()
            .await
            .map_err(|error| SeviusError::Network(error.to_string()))
    }

    pub async fn subjects(&self, degree: &str, centers: &[String]) -> Result<Vec<SeviusSubject>> {
        let mut subjects = Vec::new();
        for center in centers {
            let html = self
                .page(&[("codcentro", center), ("titulacion", degree)])
                .await?;
            subjects.extend(parse_subjects(&html, center)?);
        }
        subjects.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
        subjects.dedup_by(|left, right| left.code == right.code);
        Ok(subjects)
    }

    pub async fn documents(&self, subject: &SeviusSubject, degree: &str) -> Result<Vec<TeachingDocument>> {
        let html = self
            .page(&[
                ("codcentro", &subject.center),
                ("titulacion", degree),
                ("asignatura", &subject.code),
            ])
            .await?;
        parse_documents(&html)
    }

    pub async fn download(&self, document: &TeachingDocument, target: &Path) -> Result<()> {
        let response = self
            .http
            .post(SEVIUS_ENDPOINT)
            .form(&[(document.kind.as_str(), document.value.as_str())])
            .send()
            .await
            .map_err(|error| SeviusError::Network(error.to_string()))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(SeviusError::Http(status));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|error| SeviusError::Network(error.to_string()))?;
        if !bytes.starts_with(b"%PDF-") {
            return Err(SeviusError::Unsupported(
                "SEVIUS no devolvió un PDF válido.".to_string(),
            ));
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(target, &bytes)?;
        Ok(())
    }
}

fn parse_subjects(html: &str, center: &str) -> Result<Vec<SeviusSubject>> {
    let document = Html::parse_document(html);
    let select_selector = Selector::parse("#asignatura").expect("selector");
    let option_selector = Selector::parse("option[value]").expect("selector");
    let select = document.select(&select_selector).next().ok_or_else(|| {
        SeviusError::Unsupported(
            "SEVIUS no muestra las asignaturas. Vuelve a intentarlo más tarde.".to_string(),
        )
    })?;
    Ok(select
        .select(&option_selector)
        .filter_map(|option| {
            let code = option.value().attr("value")?.trim().to_string();
            if code.is_empty() || code == "-1" {
                return None;
            }
            let text = option.text().collect::<String>();
            let name = text
                .rsplit_once('(')
                .map(|(left, _)| left.trim().to_string())
                .filter(|value| !value.is_empty())
                .unwrap_or_else(|| text.trim().to_string());
            Some(SeviusSubject {
                code,
                name,
                center: center.to_string(),
            })
        })
        .collect())
}

fn parse_documents(html: &str) -> Result<Vec<TeachingDocument>> {
    let document = Html::parse_document(html);
    let table_selector = Selector::parse("table").expect("selector");
    let program_selector = Selector::parse("input[name=programa]").expect("selector");
    let project_selector = Selector::parse("input[name=proyecto]").expect("selector");
    let caption_selector = Selector::parse("caption").expect("selector");

    let mut result = Vec::new();
    for table in document.select(&table_selector) {
        let Some(program_input) = table.select(&program_selector).next() else {
            continue;
        };
        let program = program_input.value().attr("value").unwrap_or("").trim();
        if program.is_empty() {
            continue;
        }
        let version = table
            .select(&caption_selector)
            .next()
            .map(|caption| caption.text().collect::<String>())
            .unwrap_or_else(|| {
                program
                    .rsplit_once('/')
                    .map(|(_, last)| last.to_string())
                    .unwrap_or_else(|| program.to_string())
            });
        result.push(TeachingDocument {
            kind: "programa".to_string(),
            value: program.to_string(),
            label: format!("Programa · {}", version.trim()),
            year: String::new(),
            program: program.to_string(),
        });

        for input in table.select(&project_selector) {
            let value = input.value().attr("value").unwrap_or("").trim();
            let parts: Vec<&str> = value.split('/').collect();
            if parts.len() != 4 || !is_year(parts[1]) {
                return Err(SeviusError::GroupsChanged);
            }
            let label = input
                .ancestors()
                .filter_map(scraper::ElementRef::wrap)
                .find(|node| node.value().name() == "th" || node.value().name() == "td")
                .map(|node| node.text().collect::<String>())
                .unwrap_or_else(|| format!("Grupo {}", parts[3]));
            result.push(TeachingDocument {
                kind: "proyecto".to_string(),
                value: value.to_string(),
                label: format!("{} · {} · {}", label.trim(), parts[1], version.trim()),
                year: parts[1].to_string(),
                program: program.to_string(),
            });
        }
    }
    let mut seen = std::collections::HashSet::new();
    result.retain(|item| seen.insert((item.kind.clone(), item.value.clone())));
    Ok(result)
}

fn is_year(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[..4].iter().all(u8::is_ascii_digit)
        && bytes[5..].iter().all(u8::is_ascii_digit)
}

/// Normaliza el nombre de una asignatura para emparejarla con EV.
pub fn normalize_subject_name(value: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let decomposed = value.nfd().collect::<String>();
    let mut result = String::new();
    let mut previous_space = false;
    for character in decomposed.chars() {
        if character.is_ascii_alphanumeric() {
            result.push(character.to_ascii_lowercase());
            previous_space = false;
        } else if character.is_ascii() && !previous_space {
            result.push(' ');
            previous_space = true;
        }
    }
    result.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Empareja automáticamente una asignatura de EV con su equivalente en SEVIUS.
pub fn automatic_subject_match(course_name: &str, subjects: &[SeviusSubject]) -> Option<SeviusSubject> {
    let wanted = normalize_subject_name(course_name);
    if wanted.is_empty() {
        return None;
    }
    let exact: Vec<&SeviusSubject> = subjects
        .iter()
        .filter(|subject| normalize_subject_name(&subject.name) == wanted)
        .collect();
    if exact.len() == 1 {
        return Some(exact[0].clone());
    }
    let wanted_words: std::collections::HashSet<&str> = wanted
        .split(' ')
        .filter(|word| word.len() > 2)
        .collect();
    let mut ranked: Vec<(&SeviusSubject, f64)> = subjects
        .iter()
        .map(|subject| {
            let normalized = normalize_subject_name(&subject.name);
            let words: std::collections::HashSet<&str> = normalized
                .split(' ')
                .filter(|word| word.len() > 2)
                .collect();
            let score = if wanted_words.is_empty() {
                0.0
            } else {
                wanted_words.intersection(&words).count() as f64 / wanted_words.len() as f64
            };
            (subject, score)
        })
        .collect();
    ranked.sort_by(|left, right| right.1.partial_cmp(&left.1).unwrap_or(std::cmp::Ordering::Equal));
    let (best, score) = ranked.first().copied()?;
    let runner_up = ranked.get(1).map(|(_, score)| *score).unwrap_or(0.0);
    if score >= 0.75 && score > runner_up {
        Some(best.clone())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_subjects() {
        let html = r#"<select id="asignatura"><option value="-1">--</option><option value="1050012">Inferencia Estadística (1050012)</option></select>"#;
        let subjects = parse_subjects(html, "1").unwrap();
        assert_eq!(subjects.len(), 1);
        assert_eq!(subjects[0].code, "1050012");
        assert_eq!(subjects[0].name, "Inferencia Estadística");
    }

    #[test]
    fn extracts_programs_and_projects() {
        let html = r#"
        <table>
          <caption>Curso 2024-25</caption>
          <tr><td>Grupo 1</td><td><input name="proyecto" value="a/2024-25/b/1"></td></tr>
          <tr><td><input name="programa" value="p/2024-25/programa/1"></td></tr>
        </table>"#;
        let documents = parse_documents(html).unwrap();
        assert!(documents.iter().any(|item| item.kind == "programa"));
        let project = documents.iter().find(|item| item.kind == "proyecto").unwrap();
        assert_eq!(project.year, "2024-25");
    }

    #[test]
    fn subject_matching_prefers_exact() {
        let subjects = vec![
            SeviusSubject {
                code: "1".to_string(),
                name: "Cálculo".to_string(),
                center: "1".to_string(),
            },
            SeviusSubject {
                code: "2".to_string(),
                name: "Cálculo Numérico".to_string(),
                center: "1".to_string(),
            },
        ];
        let matched = automatic_subject_match("CALCULO", &subjects).unwrap();
        assert_eq!(matched.code, "1");
    }
}
