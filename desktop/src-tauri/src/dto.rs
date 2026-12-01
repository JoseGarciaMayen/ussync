//! Tipos que viajan entre Rust y la interfaz (JSON en camelCase).

use serde::{Deserialize, Serialize};

use ussync_core::layout::{FolderLink, LibraryLayout};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountDto {
    pub id: String,
    pub display_name: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderLinkDto {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutDto {
    pub template: String,
    #[serde(default)]
    pub ignore_segments: Vec<String>,
    #[serde(default)]
    pub max_depth: Option<usize>,
    #[serde(default)]
    pub flatten_prefixes: Vec<String>,
    #[serde(default)]
    pub folder_links: Vec<FolderLinkDto>,
}

impl From<LibraryLayout> for LayoutDto {
    fn from(layout: LibraryLayout) -> Self {
        Self {
            template: layout.template,
            ignore_segments: layout.ignore_segments,
            max_depth: layout.max_depth,
            flatten_prefixes: layout.flatten_prefixes,
            folder_links: layout
                .folder_links
                .into_iter()
                .map(|link| FolderLinkDto {
                    from: link.from,
                    to: link.to,
                })
                .collect(),
        }
    }
}

impl From<LayoutDto> for LibraryLayout {
    fn from(dto: LayoutDto) -> Self {
        LibraryLayout {
            template: dto.template,
            ignore_segments: dto.ignore_segments,
            max_depth: dto.max_depth,
            flatten_prefixes: dto.flatten_prefixes,
            folder_links: dto
                .folder_links
                .into_iter()
                .map(|link| FolderLink {
                    from: link.from,
                    to: link.to,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusDto {
    pub account: Option<AccountDto>,
    pub device_id: String,
    pub library_root: Option<String>,
    pub layout: LayoutDto,
    pub documents: usize,
    pub courses: usize,
    pub downloaded: usize,
    pub pending: usize,
    pub session_ok: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseDto {
    pub id: String,
    pub name: String,
    pub folder: Option<String>,
    pub selected: bool,
    pub academic_start: Option<i32>,
    pub is_current_academic: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeFileDto {
    pub name: String,
    pub relative_path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeDirDto {
    pub name: String,
    pub path: String,
    pub directories: Vec<TreeDirDto>,
    pub files: usize,
    pub file_items: Vec<TreeFileDto>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResultDto {
    pub documents: usize,
    pub courses: usize,
}
