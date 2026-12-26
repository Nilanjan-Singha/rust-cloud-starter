fn greeting(name: &str) -> String {
    format!("Hello, {name}! Built in the cloud with zero local build tools.")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let name = args.get(1).map(String::as_str).unwrap_or("Rustacean");
    println!("{}", greeting(name));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greeting_includes_name() {
        assert_eq!(
            greeting("World"),
            "Hello, World! Built in the cloud with zero local build tools."
        );
    }
}
