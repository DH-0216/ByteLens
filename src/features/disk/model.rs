//! FileInfo { path, size, modified }.

use std::path::PathBuf;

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

    pub fn kind(&self) -> &'static str {
        let extension = self.path.extension().unwrap_or_default();
        match extension.to_string_lossy().to_ascii_lowercase().as_str() {
            "vhd" | "vhdx" | "vmdk" | "iso" | "img" => "Disk image",
            "mp4" | "mkv" | "mov" | "avi" | "webm" => "Video",
            "jpg" | "jpeg" | "png" | "gif" | "psd" | "raw" => "Image",
            "mp3" | "wav" | "flac" => "Audio",
            "zip" | "7z" | "rar" | "tar" | "gz" | "pak" | "cab" => "Archive",
            "exe" | "msi" => "Program",
            "dll" | "sys" => "System file",
            "gguf" | "safetensors" | "onnx" => "Model weights",
            "pdf" | "docx" | "xlsx" | "pptx" => "Document",
            _ => "File",
        }
    }
}
