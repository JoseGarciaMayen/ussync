//! Cliente de Enseñanza Virtual (Blackboard Learn).

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};

use futures::StreamExt;
use serde_json::Value;

use ussync_core::model::{Document, Source};
use ussync_core::names::safe_name;

use crate::cookies::SessionCookies;

pub const EV_HOST: &str = "ev.us.es";
pub const EV_ORIGIN: &str = "https://ev.us.es";

/// Resultado de comprobar la sesión.
#[derive(Debug, Clone)]
pub enum ProfileResult {
    Valid(EvUser),
    Expired,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvUser {
    pub id: String,
    pub display_name: String,
    pub api_prefix: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvCourse {
    pub id: String,
    pub name: String,
    pub course_id: String,
    pub folder: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvDocument {
    pub document: Document,
}

#[derive(Debug, thiserror::Error)]
pub enum EvError {
    #[error("la sesión de Enseñanza Virtual ha caducado")]
    Expired,
    #[error("Enseñanza Virtual ha denegado el acceso")]
    Forbidden,
    #[error("Enseñanza Virtual respondió HTTP {0} en {1}")]
    Http(u16, String),
    #[error("Enseñanza Virtual no está disponible: {0}")]
    Network(String),
    #[error("respuesta no compatible: {0}")]
    Unsupported(String),
    #[error("{0}")]
    Message(String),
    #[error("error de E/S: {0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, EvError>;

/// Datos de una carpeta descubierta durante el recorrido del árbol.
struct Pending {
    url: String,
    parents: Vec<String>,
    content_id: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ScanOptions {
    /// Si se conoce una versión anterior de un contenido, se puede limitar el
    /// recorrido. En el PC el escaneo es manual, así que por defecto se recorre
    /// todo para no dejar documentos sin descubrir.
    pub course_filter: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct EvClient {
    http: reqwest::Client,
    cookies: SessionCookies,
}

impl EvClient {
    pub fn new(cookies: SessionCookies) -> Self {
        let http = reqwest::Client::builder()
            .user_agent("USSync Desktop")
            .pool_max_idle_per_host(16)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { http, cookies }
    }

    pub fn cookies(&self) -> &SessionCookies {
        &self.cookies
    }

    fn apply_cookie(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let header = self.cookies.header();
        if header.is_empty() {
            request
        } else {
            request.header(reqwest::header::COOKIE, header)
        }
    }

    async fn get_text(&self, url: &str) -> Result<String> {
        let response = self
            .apply_cookie(self.http.get(url))
            .send()
            .await
            .map_err(|error| EvError::Network(error.to_string()))?;
        match response.status().as_u16() {
            401 => Err(EvError::Expired),
            403 => Err(EvError::Forbidden),
            code if (400..600).contains(&code) => Err(EvError::Http(code, url.to_string())),
            _ => response
                .text()
                .await
                .map_err(|error| EvError::Network(error.to_string())),
        }
    }

    /// Comprueba el perfil del usuario autenticado.
    pub async fn verify(&self) -> ProfileResult {
        let urls = [
            format!("{EV_ORIGIN}/learn/api/public/v1/users/me"),
            format!("{EV_ORIGIN}/learn/api/v1/users/me"),
        ];
        let mut has_unauthorized = false;
        let mut has_unavailable = false;
        for url in urls {
            let response = self.apply_cookie(self.http.get(&url)).send().await;
            let Ok(response) = response else {
                has_unavailable = true;
                continue;
            };
            match response.status().as_u16() {
                200 => {
                    let body = response.text().await.unwrap_or_default();
                    if let Ok(json) = serde_json::from_str::<Value>(&body) {
                        if let Some(user) = user_from_profile(&json, &url) {
                            return ProfileResult::Valid(user);
                        }
                    }
                }
                401 => has_unauthorized = true,
                429 | 500..=599 => has_unavailable = true,
                _ => {}
            }
        }
        if has_unauthorized {
            ProfileResult::Expired
        } else if has_unavailable {
            ProfileResult::Failed("Enseñanza Virtual no está disponible ahora.".to_string())
        } else {
            ProfileResult::Failed("No se encontró una API de perfil compatible.".to_string())
        }
    }

    /// Lista las asignaturas del usuario.
    pub async fn courses(&self, user: &EvUser) -> Result<Vec<EvCourse>> {
        let id = urlencoding::encode(&user.id);
        let url = format!(
            "{EV_ORIGIN}{}/users/{}/courses?expand=course",
            user.api_prefix, id
        );
        let items = self.paged(&url).await?;
        Ok(items
            .into_iter()
            .filter_map(|membership| {
                let course = membership.get("course").cloned().unwrap_or(Value::Null);
                let id = string_field(&course, "id")
                    .or_else(|| string_field(&membership, "courseId"))
                    .filter(|value| !value.trim().is_empty())?;
                let name = string_field(&course, "name").unwrap_or_else(|| id.clone());
                let course_id = string_field(&course, "courseId").unwrap_or_else(|| id.clone());
                Some(EvCourse {
                    id,
                    name,
                    course_id,
                    folder: None,
                })
            })
            .collect::<Vec<_>>())
    }

    /// Recorre el árbol de una asignatura y devuelve todos sus documentos.
    pub async fn scan_course(
        &self,
        user: &EvUser,
        course: &EvCourse,
        on_discovered: &(dyn Fn(&[Document]) + Send + Sync),
    ) -> Result<Vec<Document>> {
        let folders = ["resource/x-bb-folder", "resource/x-bb-lesson", "resource/x-bb-module"];
        let course_id = urlencoding::encode(&course.id);
        let mut queue: VecDeque<Pending> = VecDeque::new();
        queue.push_back(Pending {
            url: format!("{EV_ORIGIN}{}/courses/{}/contents", user.api_prefix, course_id),
            parents: Vec::new(),
            content_id: None,
        });
        let mut visited: HashSet<String> = HashSet::new();
        let mut result: Vec<Document> = Vec::new();

        while !queue.is_empty() {
            let mut batch_pending = Vec::with_capacity(6);
            while batch_pending.len() < 6 {
                if let Some(next) = queue.pop_front() {
                    batch_pending.push(next);
                } else {
                    break;
                }
            }
            let fetched = futures::future::join_all(batch_pending.into_iter().map(|pending| async move {
                let res = self.paged(&pending.url).await;
                (pending, res)
            }))
            .await;

            for (pending, res) in fetched {
                let items = match res {
                    Ok(items) => items,
                    Err(EvError::Http(400 | 404, _) | EvError::Forbidden)
                        if pending.content_id.is_some() =>
                    {
                        continue
                    }
                    Err(error) => return Err(error),
                };
                for item in items {
                let content_id = string_field(&item, "id").unwrap_or_default();
                if content_id.is_empty() || !visited.insert(content_id.clone()) {
                    continue;
                }
                let title = string_field(&item, "title").unwrap_or_else(|| "Contenido".to_string());
                let handler = item
                    .get("contentHandler")
                    .and_then(|value| value.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let is_folder =
                    folders.contains(&handler.as_str()) || handler.contains("folder") || handler.contains("lesson");
                let encoded_content = urlencoding::encode(&content_id);
                let modified = string_field(&item, "modified").filter(|value| !value.is_empty());
                let parents = resolve_item_parents(&pending.parents, &title);

                if has_children(&item) && handler != "resource/x-bb-document" {
                    queue.push_back(Pending {
                        url: format!(
                            "{EV_ORIGIN}{}/courses/{}/contents/{}/children",
                            user.api_prefix, course_id, encoded_content
                        ),
                        parents: parents.clone(),
                        content_id: Some(content_id.clone()),
                    });
                }

                let available = item
                    .get("availability")
                    .and_then(|value| value.get("available"))
                    .and_then(Value::as_str);
                let mut available_from = extract_available_from(&item);
                if available_from.is_none()
                    && (available == Some("PartiallyVisible")
                        || string_field(&item, "visibility").as_deref() == Some("PARTIALLY_VISIBLE"))
                {
                    let detail_url = format!(
                        "{EV_ORIGIN}/learn/api/v1/courses/{}/contents/{}",
                        course_id, encoded_content
                    );
                    if let Ok(body) = self.get_text(&detail_url).await {
                        if let Ok(detail) = serde_json::from_str::<Value>(&body) {
                            available_from = extract_available_from(&detail);
                        }
                    }
                }

                let body_html = string_field(&item, "body").unwrap_or_default();
                if body_html.contains("bbcswebdav") {
                    let embedded = extract_embedded_documents(
                        course,
                        &content_id,
                        &parents,
                        modified.as_deref(),
                        available_from.as_deref(),
                        &body_html,
                    );
                    if !embedded.is_empty() {
                        on_discovered(&embedded);
                        result.extend(embedded);
                    }
                }

                if is_folder
                    || handler.contains("externallink")
                    || handler.contains("blti")
                    || handler == "resource/x-bb-document"
                {
                    continue;
                }

                let attachments_url = format!(
                    "{EV_ORIGIN}{}/courses/{}/contents/{}/attachments",
                    user.api_prefix, course_id, encoded_content
                );
                let attachments = match self.paged(&attachments_url).await {
                    Ok(attachments) => attachments,
                    Err(EvError::Http(400 | 404, _)) => continue,
                    Err(error) => return Err(error),
                };
                let mut batch = Vec::new();
                for attachment in attachments {
                    let attachment_id = string_field(&attachment, "id").unwrap_or_default();
                    if attachment_id.is_empty() {
                        continue;
                    }
                    let name = string_field(&attachment, "fileName")
                        .filter(|value| !value.trim().is_empty())
                        .or_else(|| string_field(&attachment, "name"))
                        .unwrap_or_else(|| attachment_id.clone());
                    let size = first_positive_integer(&attachment, &["size", "fileSize", "sizeBytes", "contentLength"]);
                    let document = Document {
                        key: format!("ev:{}:{}:{}", course.id, content_id, attachment_id),
                        source: Source::Ev,
                        course_id: course.id.clone(),
                        course_name: course.name.clone(),
                        course_folder: course.folder.clone(),
                        path: parents.clone(),
                        filename: name,
                        revision: string_field(&attachment, "modified")
                            .filter(|value| !value.is_empty())
                            .or_else(|| modified.clone()),
                        size,
                        available_from: available_from.clone(),
                        remote_available: true,
                        last_seen: now(),
                    };
                    batch.push(document);
                }
                    if !batch.is_empty() {
                        on_discovered(&batch);
                        result.extend(batch);
                    }
                }
            }
        }
        Ok(result)
    }

    /// Descarga un documento a una ruta temporal.
    pub async fn download<F>(
        &self,
        user: &EvUser,
        document: &Document,
        target: &Path,
        mut progress: F,
    ) -> Result<u64>
    where
        F: FnMut(u64, u64) + Send,
    {
        let parts: Vec<&str> = document.key.split(':').collect();
        if parts.len() != 4 || parts[0] != "ev" {
            return Err(EvError::Unsupported(format!(
                "clave de documento inesperada: {}",
                document.key
            )));
        }
        let course = urlencoding::encode(parts[1]);
        let content = urlencoding::encode(parts[2]);
        let url = if let Some(encoded) = parts[3].strip_prefix("webdav_") {
            let path = urlencoding::decode(encoded)
                .map_err(|error| EvError::Unsupported(error.to_string()))?
                .into_owned();
            normalize_webdav_url(&path)
        } else {
            let attachment = urlencoding::encode(parts[3]);
            format!(
                "{EV_ORIGIN}{}/courses/{}/contents/{}/attachments/{}/download",
                user.api_prefix, course, content, attachment
            )
        };

        let mut last_error = None;
        for attempt in 0..4 {
            match self
                .download_once(&url, target, document, &mut progress)
                .await {
                Ok(bytes) => return Ok(bytes),
                Err(EvError::Http(code, _)) if [429, 500, 502, 503, 504].contains(&code) && attempt < 3 => {
                    tokio::time::sleep(std::time::Duration::from_secs(1 << attempt)).await;
                    last_error = Some(EvError::Http(code, url.clone()));
                }
                Err(error) => return Err(error),
            }
        }
        Err(last_error.unwrap_or_else(|| EvError::Message("Descarga interrumpida tras varios intentos.".to_string())))
    }

    async fn download_once<F>(
        &self,
        url: &str,
        target: &Path,
        document: &Document,
        progress: &mut F,
    ) -> Result<u64>
    where
        F: FnMut(u64, u64) + Send,
    {
        let response = self
            .apply_cookie(self.http.get(url))
            .send()
            .await
            .map_err(|error| EvError::Network(error.to_string()))?;
        match response.status().as_u16() {
            401 => return Err(EvError::Expired),
            403 | 404 => {
                return Err(EvError::Message(
                    "Documento no disponible todavía en Enseñanza Virtual.".to_string(),
                ))
            }
            code if !(200..300).contains(&code) => return Err(EvError::Http(code, url.to_string())),
            _ => {}
        }
        let total = response.content_length().unwrap_or(0);
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let mut file = tokio::fs::File::create(target).await?;
        let mut stream = response.bytes_stream();
        let mut received = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(|error| EvError::Network(error.to_string()))?;
            tokio::io::AsyncWriteExt::write_all(&mut file, &chunk).await?;
            received += chunk.len() as u64;
            progress(received, total);
        }
        tokio::io::AsyncWriteExt::flush(&mut file).await?;
        drop(file);

        if received == 0 {
            let _ = tokio::fs::remove_file(target).await;
            return Err(EvError::Message("Enseñanza Virtual devolvió un archivo vacío.".to_string()));
        }
        if pdf_is_invalid(&document.filename, target)? {
            return Err(EvError::Message(
                "Se esperaba un PDF, pero Enseñanza Virtual devolvió otro contenido.".to_string(),
            ));
        }
        Ok(received)
    }

    async fn paged(&self, url: &str) -> Result<Vec<Value>> {
        let mut result = Vec::new();
        let mut seen = HashSet::new();
        let mut next = Some(url.to_string());
        while let Some(url) = next {
            if !seen.insert(url.clone()) {
                return Err(EvError::Unsupported("La API repitió una página.".to_string()));
            }
            let body = self.get_text(&url).await?;
            let value: Value = serde_json::from_str(&body)
                .map_err(|error| EvError::Unsupported(error.to_string()))?;
            match value {
                Value::Array(items) => {
                    result.extend(items);
                    break;
                }
                Value::Object(object) => {
                    let items = object
                        .get("results")
                        .or_else(|| object.get("items"))
                        .and_then(Value::as_array)
                        .ok_or_else(|| {
                            EvError::Unsupported("Formato de listado no compatible.".to_string())
                        })?;
                    result.extend(items.iter().cloned());
                    let next_page = object
                        .get("paging")
                        .and_then(|paging| paging.get("nextPage"))
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    if next_page.is_empty() {
                        next = None;
                    } else {
                        let resolved = reqwest::Url::parse(&url)
                            .ok()
                            .and_then(|base| base.join(next_page).ok())
                            .filter(|parsed| is_trusted(parsed.as_str()));
                        next = Some(
                            resolved
                                .ok_or_else(|| {
                                    EvError::Unsupported(
                                        "La API devolvió una página fuera de ev.us.es.".to_string(),
                                    )
                                })?
                                .to_string(),
                        );
                    }
                }
                _ => {
                    return Err(EvError::Unsupported(
                        "Formato de listado no compatible.".to_string(),
                    ))
                }
            }
        }
        Ok(result)
    }
}

/// Devuelve `true` si el archivo debería ser un PDF y no lo es.
fn pdf_is_invalid(name: &str, target: &Path) -> Result<bool> {
    if !name.to_lowercase().ends_with(".pdf") {
        return Ok(false);
    }
    let head = std::fs::read(target)?;
    let start = head
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .unwrap_or(head.len());
    let snippet = &head[start.min(head.len())..];
    Ok(!snippet.starts_with(b"%PDF-"))
}

pub fn is_trusted(url: &str) -> bool {
    reqwest::Url::parse(url)
        .map(|parsed| {
            parsed.scheme() == "https" && parsed.host_str() == Some(EV_HOST) && parsed.port_or_known_default() == Some(443)
        })
        .unwrap_or(false)
}

fn user_from_profile(json: &Value, url: &str) -> Option<EvUser> {
    let id = string_field(json, "id").filter(|value| !value.trim().is_empty())?;
    let name_object = json.get("name");
    let mut parts = Vec::new();
    if let Some(given) = name_object.and_then(|value| value.get("given")).and_then(Value::as_str) {
        if !given.is_empty() {
            parts.push(given.to_string());
        }
    }
    if let Some(family) = name_object.and_then(|value| value.get("family")).and_then(Value::as_str) {
        if !family.is_empty() {
            parts.push(family.to_string());
        }
    }
    let display = if !parts.is_empty() {
        parts.join(" ")
    } else {
        string_field(json, "name")
            .filter(|value| !value.starts_with('{'))
            .or_else(|| string_field(json, "userName"))
            .unwrap_or_else(|| id.clone())
    };
    let path = reqwest::Url::parse(url).ok()?.path().to_string();
    let api_prefix = path.strip_suffix("/users/me")?.to_string();
    Some(EvUser {
        id,
        display_name: display,
        api_prefix,
    })
}

fn has_children(item: &Value) -> bool {
    item.get("hasChildren")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn extract_available_from(item: &Value) -> Option<String> {
    let rules = item
        .get("adaptiveReleaseRules")
        .and_then(|value| value.get("rules"))
        .and_then(Value::as_array)?;
    for rule in rules {
        let criteria = match rule.get("criteria").and_then(Value::as_array) {
            Some(criteria) => criteria,
            None => continue,
        };
        for criterion in criteria {
            if string_field(criterion, "type").as_deref() == Some("Date_Range")
                && !criterion.get("negate").and_then(Value::as_bool).unwrap_or(false)
            {
                if let Some(start) = string_field(criterion, "start").filter(|value| !value.is_empty()) {
                    return Some(start);
                }
            }
        }
    }
    None
}

pub fn resolve_item_parents(parents: &[String], title: &str) -> Vec<String> {
    let clean = title.trim();
    let last = parents.last().map(|value| value.trim()).unwrap_or("");
    if clean.is_empty()
        || clean.eq_ignore_ascii_case("ultraDocumentBody")
        || clean.eq_ignore_ascii_case(last)
    {
        parents.to_vec()
    } else {
        let mut result = parents.to_vec();
        result.push(clean.to_string());
        result
    }
}

pub fn extension_for_mime_type(mime_type: &str) -> Option<&'static str> {
    match mime_type.trim().to_lowercase().as_str() {
        "application/pdf" => Some(".pdf"),
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => Some(".pptx"),
        "application/vnd.ms-powerpoint" => Some(".ppt"),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => Some(".docx"),
        "application/msword" => Some(".doc"),
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => Some(".xlsx"),
        "application/vnd.ms-excel" => Some(".xls"),
        "application/zip" | "application/x-zip-compressed" => Some(".zip"),
        "application/x-ipynb+json" => Some(".ipynb"),
        "image/png" => Some(".png"),
        "image/jpeg" | "image/jpg" => Some(".jpg"),
        "text/plain" => Some(".txt"),
        _ => None,
    }
}

/// Nombre de archivo final, coherente con la app de Android.
pub fn resolve_filename(
    display_name: &str,
    link_name: &str,
    inner_text: &str,
    mime_type: &str,
    webdav_path: &str,
) -> String {
    let mut name = if !display_name.trim().is_empty() {
        display_name.trim().to_string()
    } else if !link_name.trim().is_empty() {
        link_name.trim().to_string()
    } else if !inner_text.trim().is_empty() {
        inner_text.trim().to_string()
    } else {
        webdav_path
            .rsplit_once('/')
            .map(|(_, last)| last.to_string())
            .filter(|last| !last.is_empty())
            .unwrap_or_else(|| "documento".to_string())
    };
    let has_extension = name
        .rsplit_once('.')
        .map(|(_, extension)| {
            (2..=5).contains(&extension.len())
                && extension.chars().all(|character| character.is_ascii_alphanumeric())
        })
        .unwrap_or(false);
    if !has_extension {
        let link_extension = link_name.trim().rsplit_once('.').and_then(|(_, extension)| {
            if (2..=5).contains(&extension.len())
                && extension.chars().all(|character| character.is_ascii_alphanumeric())
            {
                Some(format!(".{extension}"))
            } else {
                None
            }
        });
        let extension = link_extension
            .or_else(|| extension_for_mime_type(mime_type).map(str::to_string));
        if let Some(extension) = extension {
            name = format!("{}{}", name.trim_end_matches(['.', ' ']), extension);
        }
    }
    safe_name(&name)
}

fn extract_embedded_documents(
    course: &EvCourse,
    content_id: &str,
    parents: &[String],
    revision: Option<&str>,
    available_from: Option<&str>,
    body_html: &str,
) -> Vec<Document> {
    if !body_html.contains("bbcswebdav") {
        return Vec::new();
    }
    let soup = scraper::Html::parse_fragment(body_html);
    let selector = scraper::Selector::parse("a").expect("selector");
    let mut documents = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();
    for link in soup.select(&selector) {
        let bbfile = link
            .value()
            .attr("data-bbfile")
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok());
        let href = link.value().attr("href").unwrap_or("").trim().to_string();
        let viewer_url = bbfile
            .as_ref()
            .and_then(|value| value.get("viewerUrl"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let raw_url = if !href.is_empty() { href } else { viewer_url };
        if !raw_url.contains("/bbcswebdav/") {
            continue;
        }
        let webdav_path = if let Some(rest) = raw_url.split_once('?').map(|(left, _)| left) {
            rest.to_string()
        } else {
            raw_url.clone()
        };
        if !seen_paths.insert(webdav_path.clone()) {
            continue;
        }
        let display_name = bbfile
            .as_ref()
            .and_then(|value| value.get("displayName"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let link_name = bbfile
            .as_ref()
            .and_then(|value| value.get("linkName"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let inner_text = link.text().collect::<String>();
        let mime_type = bbfile
            .as_ref()
            .and_then(|value| value.get("mimeType"))
            .and_then(Value::as_str)
            .unwrap_or("");
        let filename = resolve_filename(display_name, link_name, &inner_text, mime_type, &webdav_path);
        let encoded = urlencoding::encode(&webdav_path);
        documents.push(Document {
            key: format!("ev:{}:{}:webdav_{}", course.id, content_id, encoded),
            source: Source::Ev,
            course_id: course.id.clone(),
            course_name: course.name.clone(),
            course_folder: course.folder.clone(),
            path: parents.to_vec(),
            filename,
            revision: revision.map(str::to_string),
            size: None,
            available_from: available_from.map(str::to_string),
            remote_available: true,
            last_seen: now(),
        });
    }
    documents
}

fn normalize_webdav_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        trimmed.to_string()
    } else if let Some(rest) = trimmed.strip_prefix("https//") {
        format!("https://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http//") {
        format!("http://{rest}")
    } else if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else if trimmed.starts_with('/') {
        format!("{EV_ORIGIN}{trimmed}")
    } else {
        format!("{EV_ORIGIN}/{trimmed}")
    }
}

fn first_positive_integer(value: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter().find_map(|key| {
        value
            .get(*key)
            .and_then(Value::as_u64)
            .filter(|number| *number > 0)
    })
}

fn string_field(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(|value| match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    })
}

fn now() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub fn temp_download_path(directory: &Path, key: &str) -> PathBuf {
    let safe = ussync_core::names::normalize(key);
    let suffix = if safe.is_empty() {
        "documento".to_string()
    } else {
        safe.chars().take(24).collect()
    };
    directory.join(format!("ussync-{suffix}.part"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parents_skip_duplicate_or_empty_titles() {
        let parents = vec!["Material".to_string()];
        assert_eq!(resolve_item_parents(&parents, "Material"), parents);
        assert_eq!(resolve_item_parents(&parents, "  "), parents);
        assert_eq!(resolve_item_parents(&parents, "ultraDocumentBody"), parents);
        assert_eq!(
            resolve_item_parents(&parents, "Tema 1"),
            vec!["Material".to_string(), "Tema 1".to_string()]
        );
    }

    #[test]
    fn filename_uses_link_or_mime_extension() {
        assert_eq!(resolve_filename("Tema1", "a.pdf", "x", "", "/p"), "Tema1.pdf");
        assert_eq!(
            resolve_filename("Apuntes", "", "", "application/pdf", "/p"),
            "Apuntes.pdf"
        );
        assert_eq!(resolve_filename("", "", "Texto", "", "/a/b.pdf"), "Texto");
    }

    #[test]
    fn extracts_embedded_links() {
        let course = EvCourse {
            id: "c1".to_string(),
            name: "Asignatura".to_string(),
            course_id: "x".to_string(),
            folder: Some("Asignatura".to_string()),
        };
        let html = r#"<a href="/bbcswebdav/pid-1/tema1.pdf" data-bbfile='{"displayName":"Tema 1","mimeType":"application/pdf"}'>ver</a>"#;
        let docs = extract_embedded_documents(&course, "content1", &[], Some("r1"), None, html);
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].filename, "Tema 1.pdf");
        assert!(docs[0].key.starts_with("ev:c1:content1:webdav_"));
    }

    #[test]
    fn normalizes_absolute_and_malformed_webdav_urls() {
        assert_eq!(
            normalize_webdav_url("/bbcswebdav/pid-1/xid-1"),
            "https://ev.us.es/bbcswebdav/pid-1/xid-1"
        );
        assert_eq!(
            normalize_webdav_url("https://ev.us.es/bbcswebdav/pid-1/xid-1"),
            "https://ev.us.es/bbcswebdav/pid-1/xid-1"
        );
        assert_eq!(
            normalize_webdav_url("https//ev.us.es/bbcswebdav/pid-1/xid-1"),
            "https://ev.us.es/bbcswebdav/pid-1/xid-1"
        );
    }
}
