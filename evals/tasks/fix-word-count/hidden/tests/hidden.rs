use words::word_count;

#[test]
fn hidden() {
    assert_eq!(word_count(""), 0);
    assert_eq!(word_count("  a   b \n c\t"), 3);
}
