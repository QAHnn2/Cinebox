//! 媒体库扫描：只读文件系统，产出结构化的影片信息，不涉及数据库。

pub mod name;
pub mod nfo;
mod scan;

pub use name::{parse_folder_title_year, parse_name, ParsedName};
pub use nfo::{parse_nfo, parse_nfo_bytes, Nfo, NfoActor};
pub use scan::{
    scan_folder, ScanOptions, ScanOutput, ScannedExtra, ScannedFile, ScannedImage, ScannedMovie, ScannedSubtitle, VIDEO_EXTS,
};
