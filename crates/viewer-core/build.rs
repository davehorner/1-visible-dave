use std::{fs, io::Write, path::PathBuf};
fn main() {
    let root = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap())
        .join("../../data/visibledave-SAGITTAL_wrapped_spaced_fixed");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut files: Vec<_> = fs::read_dir(&root)
        .expect("MRI DICOM source directory is missing")
        .map(|f| f.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "dcm"))
        .collect();
    files.sort();
    assert_eq!(files.len(), 124, "Expected the complete MRI series");
    let target = PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("mri-dicoms.pack.gz");
    let mut encoder = flate2::GzBuilder::new().mtime(0).write(
        fs::File::create(target).unwrap(),
        flate2::Compression::best(),
    );
    encoder.write_all(b"VDICOM01").unwrap();
    encoder
        .write_all(&(files.len() as u32).to_le_bytes())
        .unwrap();
    for file in files {
        println!("cargo:rerun-if-changed={}", file.display());
        let bytes = fs::read(file).unwrap();
        encoder
            .write_all(&(bytes.len() as u32).to_le_bytes())
            .unwrap();
        encoder.write_all(&bytes).unwrap();
    }
    encoder.finish().unwrap();
}
