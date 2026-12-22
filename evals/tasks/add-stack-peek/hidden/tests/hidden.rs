use stack::Stack;

#[test]
fn hidden() {
    let mut s = Stack::default();
    assert_eq!((s.len(), s.peek().map(|v| *std::borrow::Borrow::<i64>::borrow(&v))), (0, None));
    s.push(1);
    s.push(2);
    assert_eq!(s.len(), 2);
    assert_eq!(s.peek().map(|v| *std::borrow::Borrow::<i64>::borrow(&v)), Some(2));
    assert_eq!(s.len(), 2);
}
