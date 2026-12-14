//! The dialog and file I/O run off the sampling and UI threads.
use std::{
    io::{self, Write},
    path::Path,
    sync::mpsc,
};
use taskmanager_core::state::system::ExportJob;

pub fn start(ext: &'static str, body: String) -> Result<Option<ExportJob>, String> {
    let (tx, rx) = mpsc::channel();
    let queue = agg_gui::ui_thread::current_queue();
    std::thread::Builder::new()
        .name("system-export".into())
        .spawn(move || {
            let path = rfd::FileDialog::new()
                .add_filter(ext, &[ext])
                .set_file_name(format!("SystemInfo.{ext}"))
                .save_file();
            let result = path.map_or(Ok(()), |path| save(&path, &body));
            let _ = tx.send(result.map_err(|e| e.to_string()));
            queue.signal_async_state_change();
        })
        .map_err(|e| e.to_string())?;
    Ok(Some(rx))
}

fn save(path: &Path, body: &str) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    file.write_all(body.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn replaces_chosen_report_without_leaving_partial_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("facts.txt");
        super::save(&path, "old report").unwrap();
        super::save(&path, "Mémoria").unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "Mémoria");
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }
}
