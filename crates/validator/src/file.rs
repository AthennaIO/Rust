//! What the rules of files read of a file, as an upload of a form.

/// A file received in the data, as an upload of a form. The types of the files, as the
/// `UploadedFile` of `athenna-http`, give what the rules of files read.
#[doc(hidden)]
pub trait File {
    /// The size, in bytes.
    fn size(&self) -> u64;

    /// The name that the client gave it.
    fn client_name(&self) -> &str;

    /// The type, from its bytes: `None` when they do not tell it.
    fn content_type(&self) -> Option<&str>;

    /// The extension of the type, from its bytes.
    fn extension(&self) -> Option<&str>;
}

/// One file, or the files of a list: a rule of files checks each one.
#[doc(hidden)]
pub trait Files {
    /// Each file, with its place in a list.
    fn each_file(&self) -> Vec<(Option<usize>, &dyn File)>;
}

impl<T: File> Files for T {
    fn each_file(&self) -> Vec<(Option<usize>, &dyn File)> {
        vec![(None, self)]
    }
}

impl<T: File> Files for Vec<T> {
    fn each_file(&self) -> Vec<(Option<usize>, &dyn File)> {
        self.iter()
            .enumerate()
            .map(|(index, file)| (Some(index), file as &dyn File))
            .collect()
    }
}
