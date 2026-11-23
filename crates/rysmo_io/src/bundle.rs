//! A model download, optionally bundled with local image companions.
pub struct Download {
    pub bytes: Vec<u8>,
    pub packaged: bool,
    pub warnings: Vec<String>,
}

pub fn model(
    name: &str,
    bytes: Vec<u8>,
    images: Vec<(String, Vec<u8>)>,
    warnings: Vec<String>,
) -> Result<Download, String> {
    let packaged = !images.is_empty();
    let bytes = if packaged {
        let mut files = images;
        files.insert(0, (name.into(), bytes));
        crate::archive::zip(&files)?
    } else {
        bytes
    };
    Ok(Download { bytes, packaged, warnings })
}
