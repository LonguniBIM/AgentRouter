//! Test double for `agy`. M2 adds scenario files keyed by USERPROFILE.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["usage", "--json"] => println!(
            "{}",
            serde_json::json!({ "status": "SUCCESS", "command": { "name": "usage", "data": { "groups": [] } } })
        ),
        ["login", "--status"] => {
            eprintln!("Error: not signed in");
            std::process::exit(1);
        }
        _ => std::process::exit(2),
    }
}
