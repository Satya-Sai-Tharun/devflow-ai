pub fn word_count(text: &str) -> usize {
    text.split(' ').count()
}

#[test]
fn counts() {
    assert_eq!(word_count("a b"), 2);
}
