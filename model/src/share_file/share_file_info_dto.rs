use getset::{CopyGetters, Getters};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Getters, CopyGetters)]
pub struct ShareFileInfoDto {
    #[get = "pub"]
    file_name: String,
    #[get = "pub"]
    mime_type: String,
    #[get_copy = "pub"]
    is_image: bool,
    #[get_copy = "pub"]
    file_size: i32,
    /// Whether the uploader allowed the recipient to download the file and remove it in
    /// one step. Defaults to `false` so a response from a server without the field — or a
    /// link created before the checkbox existed — never offers the removal.
    #[serde(default)]
    #[get_copy = "pub"]
    remove_on_download: bool,
}

impl ShareFileInfoDto {
    pub fn new(
        file_name: String,
        mime_type: String,
        is_image: bool,
        file_size: i32,
        remove_on_download: bool,
    ) -> Self {
        Self { file_name, mime_type, is_image, file_size, remove_on_download }
    }
}
