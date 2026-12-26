use std::{io, path::Path, sync::OnceLock};

type Reader = fn(&Path) -> io::Result<Option<Vec<u8>>>;
static READER: OnceLock<Reader> = OnceLock::new();

/// Opt an embedding CLI into its own admitted preference reads. Install the
/// reader before using any presentation API. Writes and other consumers keep
/// their existing file paths and behavior.
pub fn set_reader(reader: Reader) {
    READER.get_or_init(|| reader);
}

pub(crate) fn read_if_configured(path: &Path) -> Option<io::Result<Option<Vec<u8>>>> {
    READER.get().map(|reader| reader(path))
}
