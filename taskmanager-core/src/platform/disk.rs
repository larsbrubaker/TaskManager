//! Legacy scan metadata retained for opening and saving older recordings.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Summary {
    pub root: String,
    pub files: u64,
    pub bytes: u64,
    pub skipped: u64,
    pub limited: bool,
    pub types: [u64; 7],
    pub folders: Vec<(String, u64)>,
    #[serde(default)]
    pub folder_types: Vec<usize>,
    #[serde(default)]
    pub direct: u64,
}
