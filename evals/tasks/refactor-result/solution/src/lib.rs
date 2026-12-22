pub fn parse_port(text: &str) -> Result<u16, String> {
    match text.trim().parse() {
        Ok(0) | Err(_) => Err(format!("not a port: {text}")),
        Ok(port) => Ok(port),
    }
}

pub fn address(host: &str, port: &str) -> Result<String, String> {
    Ok(format!("{host}:{}", parse_port(port)?))
}
