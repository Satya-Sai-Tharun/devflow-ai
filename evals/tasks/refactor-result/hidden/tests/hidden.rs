use config::parse_port;

#[test]
fn hidden() {
    assert_eq!(parse_port(" 80 "), Ok::<u16, String>(80));
    for bad in ["", "x", "0", "70000", "-1"] {
        assert!(parse_port(bad).is_err(), "{bad}");
    }
}
