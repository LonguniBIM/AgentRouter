# Local quality gate (PLAN-AI-Quota-5.0 M0): format, lint, test.
$ErrorActionPreference = 'Stop'
cargo fmt --all -- --check; if ($LASTEXITCODE) { exit $LASTEXITCODE }
cargo clippy --workspace --all-targets -- -D warnings; if ($LASTEXITCODE) { exit $LASTEXITCODE }
cargo test --workspace; exit $LASTEXITCODE
