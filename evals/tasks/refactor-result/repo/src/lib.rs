pub fn parse_port(text: &str) -> u16 {
    text.trim().parse().unwrap()
}

pub fn address(host: &str, port: &str) -> String {
    format!("{host}:{}", parse_port(port))
}
