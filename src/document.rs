use gtk::gio::prelude::*;
use gtk::{gio, glib};

use std::fs;
use std::io;
use std::path::Path;

pub fn load(path: &Path) -> io::Result<String> {
    let text = fs::read_to_string(path)?;

    if text.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The file contains invalid text data",
        ));
    }

    Ok(text)
}

pub fn save(path: &Path, text: &str) -> Result<(), glib::Error> {
    let file = gio::File::for_path(path);

    file.replace_contents(
        text.as_bytes(),
        None,
        false,
        gio::FileCreateFlags::empty(),
        gio::Cancellable::NONE,
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_round_trip() {
        let (file, stream) = gio::File::new_tmp(Some("inknote-XXXXXX")).unwrap();

        stream.close(gio::Cancellable::NONE).unwrap();

        let path = file.path().unwrap();
        let original = "# Test\n\n**Markdown** — café\n";

        save(&path, original).unwrap();

        let loaded = load(&path).unwrap();

        fs::remove_file(&path).unwrap();

        assert_eq!(loaded, original);
    }
}
