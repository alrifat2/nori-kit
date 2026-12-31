use super::*;

#[test]
fn a_move_never_replaces_what_is_already_there() {
    let folder = std::env::temp_dir().join(format!("nori-moving-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let path = |name: &str| folder.join(name);
    fs::write(path("a"), "a").unwrap();
    fs::write(path("b"), "b").unwrap();
    let blocked = move_without_replacing(&path("a"), &path("b")).unwrap_err();
    let kept = fs::read(path("b")).unwrap();
    move_without_replacing(&path("a"), &path("c")).unwrap();
    let moved = fs::read(path("c")).unwrap();
    let left = path("a").exists();
    fs::remove_dir_all(&folder).unwrap();
    assert_eq!(blocked.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!((kept, moved, left), (b"b".to_vec(), b"a".to_vec(), false));
}
