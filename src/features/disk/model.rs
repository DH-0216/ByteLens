//! FileInfo { path, size, modified }.

use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct FileInfo {
    pub path: PathBuf,
    pub size: u64,
    /// Windows FILETIME (100 ns ticks since 1601, UTC).
    pub modified: u64,
}

impl FileInfo {
    pub fn name(&self) -> std::borrow::Cow<'_, str> {
        self.path.file_name().unwrap_or_default().to_string_lossy()
    }
}

/// The type of a file, by its extension.
pub fn kind(path: &Path) -> &'static str {
    let extension = path.extension().unwrap_or_default();
    match extension.to_string_lossy().to_ascii_lowercase().as_str() {
        "vhd" | "vhdx" | "vmdk" | "iso" | "img" => "Disk image",
        // Not "ts": nearly all of those are TypeScript code.
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v" | "wmv" | "flv" | "mpg" | "mpeg" => "Video",
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "heic" | "avif" | "tif" | "tiff"
        | "svg" | "psd" | "raw" | "dng" | "cr2" | "nef" | "arw" => "Image",
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "wma" => "Audio",
        "zip" | "7z" | "rar" | "tar" | "gz" | "pak" | "cab" => "Archive",
        "exe" | "msi" => "Program",
        "dll" | "sys" => "System file",
        "gguf" | "safetensors" | "onnx" => "Model weights",
        "pdf" | "docx" | "xlsx" | "pptx" | "doc" | "xls" | "ppt" | "odt" | "ods" | "odp"
        | "rtf" | "epub" | "csv" | "txt" => "Document",
        _ => "File",
    }
}
