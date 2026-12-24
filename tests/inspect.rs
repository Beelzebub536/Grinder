mod common;
use common::*;
use grinder::core::clip::Clip;
use grinder::core::inspect::inspect;

#[test]
fn header_and_format() {
    let r = load(Opts::default());
    let o = inspect(&r, &Clip::new("a", 4, 30), &[0], &["rhand".into()]).unwrap();
    assert_eq!(o, "cm fwd,up,right\nf0 rhand 0,145,70");
}

#[test]
fn unknown_name_suggests() {
    let r = load(Opts::default());
    assert_eq!(
        inspect(&r, &Clip::new("a", 4, 30), &[0], &["rhnd".into()]).unwrap_err(),
        "unknown 'rhnd' (did you mean 'rhand'?)"
    );
}

#[test]
fn com_supported() {
    let r = load(Opts::default());
    let o = inspect(
        &r,
        &Clip::new("a", 4, 30),
        &[0, 4],
        &["com".into(), "l_shin".into()],
    )
    .unwrap();
    assert_eq!(o.lines().count(), 3);
    assert!(o.lines().nth(2).unwrap().starts_with("f4 com 0,"), "{o}");
}
