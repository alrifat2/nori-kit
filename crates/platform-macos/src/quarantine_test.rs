use std::fs;

use super::*;

#[test]
fn a_download_mark_is_carried_to_another_file() {
    let folder = std::env::temp_dir().join(format!("nori-quarantine-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let (from, to) = (folder.join("a"), folder.join("b"));
    fs::write(&from, "").unwrap();
    fs::write(&to, "").unwrap();
    let before = Quarantine::of(&from).unwrap().is_none();
    let mark = b"0083;00000000;Nori Test;".to_vec();
    Quarantine(mark.clone()).put_on(&from).unwrap();
    let found = Quarantine::of(&from).unwrap().unwrap();
    found.put_on(&to).unwrap();
    let carried = Quarantine::of(&to).unwrap().unwrap();
    fs::remove_dir_all(&folder).unwrap();
    assert!(before);
    assert!(!carried.0.is_empty());
    assert_eq!(carried.0, found.0);
}
